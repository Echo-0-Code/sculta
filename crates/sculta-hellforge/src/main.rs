//! `sculta-hellforge`: write a script's model onto the joints of an existing skeleton.
//!
//! Exit codes: `0` success, `1` the export failed, `2` wrong use.

use sculta_core::Scene;
use sculta_hellforge::{check, export, Axes, Options, Skeleton};
use sculta_lang::{eval_script_typed, Dialect};
use std::process::ExitCode;

const HELP: &str = "\
sculta-hellforge: HellForge models from Sculta scripts

USAGE:
  sculta-hellforge export <model.sculta> --skeleton <file.gltf|glb> --out <file.glb> [OPTIONS]
      --body <joint>        Name the mesh of this joint `body` (the others are `mesh_<joint>`)
      --material <name>     Name of the one material (default: m_weapon)
      --atlas-size <px>     Texture side the UV atlas is laid out for (default: 2048)
      --textures            Bake the textures too, next to the model: <file>_data.png (relief, shadow,
                            wear), <file>_zones_0.png, <file>_zones_1.png and <file>_lut_rows.json
      --zones <file.json>   Materials of your own names: {\"PAINT\": {\"like\": \"body\", \"row\": 3}, ...}
      --drop-hidden         Drop faces no one can see, and turn faces that only show their back
      --root <joint>        First joint to read (default: `root` in a .gltf, every node in a .glb)
      --axes z-up|y-up      Axes of the skeleton file (default: z-up for a .gltf, y-up for a .glb)
  sculta-hellforge check <model.sculta>
      Look for loose parts, faces seen from behind and faces that flicker; export does it too
  sculta-hellforge joints <file.gltf|glb> [--root <joint>] [--axes z-up|y-up]
      Print a bone(...) line per joint, to start a script from
";

/// Why the program stops: wrong use, or a failure.
enum Stop {
    Usage(String),
    Failed(String),
}

#[derive(Default)]
struct Args {
    input: Option<String>,
    skeleton: Option<String>,
    out: Option<String>,
    root: Option<String>,
    axes: Option<Axes>,
    options: Options,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first().map(|(first, rest)| (first.as_str(), rest)) {
        Some(("export", rest)) => parse(rest, true).and_then(run_export),
        Some(("check", rest)) => run_check(rest),
        Some(("joints", rest)) => parse(rest, false).and_then(run_joints),
        Some(("help" | "--help" | "-h", _)) => {
            print!("{HELP}");
            Ok(())
        }
        Some((other, _)) => Err(Stop::Usage(format!("unknown command '{other}'"))),
        None => Err(Stop::Usage("no command given".into())),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Stop::Usage(e)) => {
            eprintln!("error: {e}\n\n{HELP}");
            ExitCode::from(2)
        }
        Err(Stop::Failed(e)) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn parse(args: &[String], exporting: bool) -> Result<Args, Stop> {
    let mut out = Args::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| Stop::Usage(format!("{arg} needs a value")));
        match arg.as_str() {
            "--root" => out.root = Some(value()?),
            "--axes" => {
                out.axes = Some(match value()?.as_str() {
                    "z-up" => Axes::ZUp,
                    "y-up" => Axes::YUp,
                    other => return Err(Stop::Usage(format!("--axes is z-up or y-up, not '{other}'"))),
                });
            }
            "--skeleton" if exporting => out.skeleton = Some(value()?),
            "--out" | "-o" if exporting => out.out = Some(value()?),
            "--body" if exporting => out.options.body = Some(value()?),
            "--material" if exporting => out.options.material = value()?,
            "--textures" if exporting => out.options.textures = true,
            "--drop-hidden" if exporting => out.options.drop_hidden = true,
            "--zones" if exporting => {
                let path = value()?;
                out.options.zones = serde_json::from_slice(&read(&path)?).map_err(|e| Stop::Usage(format!("{path}: {e}")))?;
            }
            "--atlas-size" if exporting => {
                let text = value()?;
                out.options.atlas_size =
                    text.parse().map_err(|_| Stop::Usage(format!("--atlas-size is a number of pixels, not '{text}'")))?;
            }
            file if !file.starts_with('-') && out.input.is_none() => out.input = Some(file.into()),
            other => return Err(Stop::Usage(format!("unexpected '{other}'"))),
        }
    }
    Ok(out)
}

fn write(path: &str, data: &[u8]) -> Result<(), Stop> {
    std::fs::write(path, data).map_err(|e| Stop::Failed(format!("write {path}: {e}")))
}

fn read(path: &str) -> Result<Vec<u8>, Stop> {
    std::fs::read(path).map_err(|e| Stop::Failed(format!("read {path}: {e}")))
}

fn skeleton(path: &str, args: &Args) -> Result<Skeleton, Stop> {
    Skeleton::read(&read(path)?, args.root.as_deref(), args.axes).map_err(Stop::Failed)
}

/// The model that a script makes.
fn scene(path: &str) -> Result<Scene, Stop> {
    let script = String::from_utf8(read(path)?).map_err(|_| Stop::Failed(format!("{path} is not UTF-8 text")))?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &script).map_err(|e| Stop::Failed(format!("{path}: {e}")))?;
    Ok(scene)
}

fn print_json(report: &impl serde::Serialize) -> Result<(), Stop> {
    println!("{}", serde_json::to_string_pretty(report).map_err(|e| Stop::Failed(e.to_string()))?);
    Ok(())
}

fn run_check(args: &[String]) -> Result<(), Stop> {
    match args {
        [input] if !input.starts_with('-') => print_json(&check(&scene(input)?)),
        _ => Err(Stop::Usage("check needs one script".into())),
    }
}

fn run_joints(args: Args) -> Result<(), Stop> {
    let file = args.input.as_deref().ok_or_else(|| Stop::Usage("joints needs a skeleton file".into()))?;
    print!("{}", skeleton(file, &args)?.bone_lines());
    Ok(())
}

fn run_export(args: Args) -> Result<(), Stop> {
    let (Some(input), Some(joints), Some(out)) = (&args.input, &args.skeleton, &args.out) else {
        return Err(Stop::Usage("export needs a script, --skeleton and --out".into()));
    };
    let joints = skeleton(joints, &args)?;
    let scene = scene(input)?;
    let done = export(&scene, &joints, &args.options).map_err(Stop::Failed)?;
    write(out, &done.glb)?;
    if let Some(textures) = &done.textures {
        let stem = out.strip_suffix(".glb").unwrap_or(out);
        write(&format!("{stem}_data.png"), &textures.base_data)?;
        write(&format!("{stem}_zones_0.png"), &textures.zones[0])?;
        write(&format!("{stem}_zones_1.png"), &textures.zones[1])?;
        write(&format!("{stem}_lut_rows.json"), textures.lut_rows.as_bytes())?;
    }
    print_json(&done.report)
}
