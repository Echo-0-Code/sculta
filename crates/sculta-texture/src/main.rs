//! `sculta-texture`: cooks texture recipes to PNG files. See `docs/textures.md`.

use sculta_texture::{node_help, Recipe, Surface, SURFACES};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
sculta-texture: tiling PBR textures from text recipes

  sculta-texture cook <recipe.tcgraph or built-in surface> --out <folder> [options]
      Writes <name>_basecolor.png, _normal.png, _orm.png and _height.png, whichever the
      recipe has outputs for. `sculta-gamedev compile --texture <material>=<folder>` reads them.
      --size <n>          Width in pixels (default: the recipe's `size`, or 512)
      --seed <n>          Another surface of the same kind
      --set <name>=<v>    Set a parameter the recipe exposes (repeatable; up to four values: 1,0.5,0)
      --retro             Only a colour map, 64 pixels wide (or --size) and in 16 colours
      --name <name>       Start of the file names (default: the recipe's file name)

  sculta-texture surfaces
      Lists the built-in surfaces

  sculta-texture nodes [<text>]
      Lists the node kinds whose name or description contains <text>
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            print!("{HELP}");
            Ok(())
        }
        Some("cook") => cook(&args[1..]),
        Some("surfaces") => {
            for s in SURFACES {
                println!("{:<9} {}", s.name, s.about());
            }
            Ok(())
        }
        Some("nodes") => {
            print!("{}", node_help(args.get(1).map_or("", String::as_str)));
            Ok(())
        }
        Some(other) => Err(format!("unknown command '{other}' (run `sculta-texture --help`)")),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn cook(args: &[String]) -> Result<(), String> {
    let (mut recipe, mut out, mut size, mut seed, mut name) = (None, None, None, 0, None);
    let mut sets = Vec::new();
    let mut retro = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value()?)),
            "--size" => size = Some(number(arg, value()?)?),
            "--seed" => seed = number(arg, value()?)?,
            "--retro" => retro = true,
            "--name" => name = Some(value()?.clone()),
            "--set" => sets.push(value()?),
            flag if flag.starts_with('-') => return Err(format!("unknown option '{flag}'")),
            _ if recipe.is_none() => recipe = Some(PathBuf::from(arg)),
            extra => return Err(format!("one recipe at a time, got '{extra}' too")),
        }
    }
    let path = recipe.ok_or("which recipe? (run `sculta-texture --help`)")?;
    let out = out.ok_or("--out <folder> is missing")?;
    let name = match name {
        Some(name) => name,
        None => path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
    };

    let mut recipe = match path.to_str().and_then(Surface::find) {
        Some(surface) => Recipe::parse(surface.recipe, Path::new(""))?,
        None => Recipe::load(&path)?,
    };
    recipe.reseed(seed);
    for set in sets {
        let (key, values) = set
            .split_once('=')
            .ok_or_else(|| format!("--set needs <name>=<value>, got '{set}'"))?;
        let values: Vec<f32> = values
            .split(',')
            .map(|v| number("--set", v.trim()))
            .collect::<Result<_, _>>()?;
        recipe.set(key, &values)?;
    }
    for warning in recipe.unknown_settings() {
        eprintln!("warning: {warning}");
    }
    let maps = if retro { recipe.cook_retro(size.unwrap_or(64))? } else { recipe.cook(size)? };
    for note in &maps.notes {
        eprintln!("note: {note}");
    }

    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let file = |map: &str| out.join(format!("{name}_{map}.png"));
    let mut written = Vec::new();
    for (map, png) in maps.files() {
        write(&file(map), png)?;
        written.push(map);
    }
    for map in ["basecolor", "normal", "orm", "height"] {
        if !written.contains(&map) && file(map).exists() {
            eprintln!(
                "warning: {} is from an earlier cook; this recipe has no such map",
                file(map).display()
            );
        }
    }
    println!(
        "COOKED {name} {}x{} -> {} ({})",
        maps.width,
        maps.height,
        out.display(),
        written.join(", ")
    );
    Ok(())
}

fn number<T: std::str::FromStr>(option: &str, text: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{option}: '{text}' is not a valid number"))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}
