use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
const WINDOW_ICON_SIZE: u32 = 64;

fn main() -> Result<(), Box<dyn Error>> {
    run()
}

fn run() -> Result<(), Box<dyn Error>> {
    let manifest_dir = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR")
            .ok_or("CARGO_MANIFEST_DIR was not set for the app build script")?,
    );
    let icon_source = manifest_dir.join("../../keplerYard-icon.svg");
    let windows_manifest = manifest_dir.join("windows/kepleryard.exe.manifest");

    println!("cargo:rerun-if-changed={}", icon_source.display());
    println!("cargo:rerun-if-changed={}", windows_manifest.display());

    let output_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR was not set")?);
    let icon_path = output_dir.join("kepleryard.ico");
    render_icons(
        &icon_source,
        &icon_path,
        &output_dir.join("kepleryard-window-icon.rgba"),
    )?;

    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }

    let mut resource = winres::WindowsResource::new();
    resource.set_icon(&icon_path.to_string_lossy());
    resource.set_manifest_file(&windows_manifest.to_string_lossy());

    let version = format!(
        "{}.{}.{}.0",
        env::var("CARGO_PKG_VERSION_MAJOR")?,
        env::var("CARGO_PKG_VERSION_MINOR")?,
        env::var("CARGO_PKG_VERSION_PATCH")?
    );
    resource
        .set("CompanyName", "BleckWolf25")
        .set("FileDescription", "KeplerYard orbital flight simulator")
        .set("FileVersion", &version)
        .set("InternalName", "KeplerYard")
        .set("OriginalFilename", "KeplerYard.exe")
        .set("ProductName", "KeplerYard")
        .set("ProductVersion", &version);
    resource.compile().map_err(std::io::Error::other)?;
    Ok(())
}

fn render_icons(
    svg_path: &Path,
    icon_path: &Path,
    window_icon_path: &Path,
) -> Result<(), Box<dyn Error>> {
    let svg = fs::read(svg_path)?;
    let tree = resvg::usvg::Tree::from_data(
        &svg,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )?;
    let mut images = Vec::with_capacity(ICON_SIZES.len());
    let mut window_icon_rgba = None;

    for size in ICON_SIZES {
        let mut pixmap =
            resvg::tiny_skia::Pixmap::new(size, size).ok_or("could not allocate icon image")?;
        let scale = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        if size == WINDOW_ICON_SIZE {
            window_icon_rgba = Some(unpremultiply_rgba(pixmap.data()));
        }
        images.push((size, pixmap.encode_png()?));
    }

    fs::write(icon_path, encode_ico(&images))?;
    fs::write(
        window_icon_path,
        window_icon_rgba.ok_or("window icon size is missing")?,
    )?;
    Ok(())
}

fn unpremultiply_rgba(pixels: &[u8]) -> Vec<u8> {
    let mut rgba = pixels.to_vec();
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for pixel in pixels {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 {
            pixel[..3].fill(0);
        } else if alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    rgba
}

fn encode_ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut output = Vec::new();
    output.extend_from_slice(&0_u16.to_le_bytes());
    output.extend_from_slice(&1_u16.to_le_bytes());
    output.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = 6 + 16 * images.len() as u32;
    for (size, png) in images {
        let dimension = if *size == 256 { 0 } else { *size as u8 };
        output.push(dimension);
        output.push(dimension);
        output.push(0);
        output.push(0);
        output.extend_from_slice(&1_u16.to_le_bytes());
        output.extend_from_slice(&32_u16.to_le_bytes());
        output.extend_from_slice(&(png.len() as u32).to_le_bytes());
        output.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }

    for (_, png) in images {
        output.extend_from_slice(png);
    }
    output
}
