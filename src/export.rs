use std::borrow::Cow;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use glam::UVec2;

use crate::core::version::Version;
use crate::files::{destination, name};
use crate::worker::Worker;

#[derive(Debug)]
pub struct Image {
    pub size: UVec2,
    pub pixels: Vec<u8>,
}

impl Image {
    pub fn new(size: UVec2) -> Self {
        Self {
            size,
            pixels: vec![0; size.x as usize * size.y as usize * 4],
        }
    }

    pub fn write_row(&mut self, start: UVec2, row: &[u8]) {
        let offset = (start.y as usize * self.size.x as usize + start.x as usize) * 4;
        self.pixels[offset..offset + row.len()].copy_from_slice(row);
    }

    pub fn write_png(&self, output: impl Write) -> Result<(), png::EncodingError> {
        let mut encoder = png::Encoder::new(output, self.size.x, self.size.y);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()
    }
}

#[derive(Debug)]
pub enum Job {
    Copy(Image),
    Encode(Version, Image),
    Save,
    Forget,
}

#[derive(Debug)]
pub enum Outcome {
    Encoded,
    Forgotten,
    Finished(Result<String, String>),
}

type Encoded = Vec<(Version, Vec<u8>)>;

pub fn worker(notify: impl Fn() + Send + 'static) -> Worker<Job, Outcome> {
    let mut clipboard = None;
    let mut encoded = Encoded::new();
    Worker::new(notify, move |job| match job {
        Job::Copy(image) => Outcome::Finished(copy(&mut clipboard, image)),
        Job::Encode(version, image) => {
            let mut bytes = Vec::new();
            match image.write_png(&mut bytes) {
                Ok(()) => {
                    encoded.push((version, bytes));
                    Outcome::Encoded
                }
                Err(error) => {
                    encoded.clear();
                    Outcome::Finished(Err(format!("Não foi possível gerar o PNG: {error}")))
                }
            }
        }
        Job::Forget => {
            encoded.clear();
            Outcome::Forgotten
        }
        Job::Save => Outcome::Finished(save_with_dialog(&std::mem::take(&mut encoded))),
    })
}

fn suffix(version: Version) -> &'static str {
    match version {
        Version::Screen => "tela",
        Version::Shaded => "contorno",
        Version::Skeleton => "openpose",
        Version::Depth => "profundidade",
        Version::Normals => "normais",
        Version::Edges => "bordas",
    }
}

fn save_with_dialog(images: &[(Version, Vec<u8>)]) -> Result<String, String> {
    let title = match images.len() {
        1 => "Salvar imagem",
        _ => "Salvar imagens: escolha o começo do nome",
    };
    let Some(chosen) = rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Imagem PNG", &["png"])
        .set_file_name("pose.png")
        .save_file()
    else {
        return Ok("Nenhum arquivo escolhido.".to_owned());
    };
    let saved = match images {
        [(_, png)] => destination(&chosen, "png").and_then(|path| {
            std::fs::write(&path, png).map_err(|error| error.to_string())?;
            Ok(format!("Salvo: {}", name(&path)))
        }),
        images => save_set(&chosen, images),
    };
    saved.map_err(|error| format!("Não foi possível salvar: {error}"))
}

fn save_set(chosen: &Path, images: &[(Version, Vec<u8>)]) -> Result<String, String> {
    let is_png = chosen
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
    let base = if is_png {
        chosen.with_extension("")
    } else {
        chosen.to_owned()
    };
    let named = |ending: String| {
        let mut path = base.clone().into_os_string();
        path.push(ending);
        PathBuf::from(path)
    };
    let set = |start: &str| -> Vec<PathBuf> {
        let ending = |version| format!("{start}-{}.png", suffix(version));
        let paths = images.iter().map(|(version, _)| named(ending(*version)));
        paths.collect()
    };
    let start = (1..)
        .map(|number| match number {
            1 => String::new(),
            _ => format!("-{number}"),
        })
        .find(|start| set(start).iter().all(|path| !path.exists()))
        .unwrap_or_default();
    for (path, (_, png)) in set(&start).iter().zip(images) {
        File::create_new(path)
            .and_then(|mut file| file.write_all(png))
            .map_err(|error| format!("{}: {error}", name(path)))?;
    }
    let shown = name(&named(start));
    Ok(format!("{} imagens salvas: {shown}-…", images.len()))
}

fn copy(clipboard: &mut Option<arboard::Clipboard>, image: Image) -> Result<String, String> {
    let failed = |error| format!("Não foi possível copiar: {error}");
    let clipboard = match clipboard {
        Some(clipboard) => clipboard,
        None => clipboard.insert(arboard::Clipboard::new().map_err(failed)?),
    };
    clipboard
        .set_image(arboard::ImageData {
            width: image.size.x as usize,
            height: image.size.y as usize,
            bytes: Cow::Owned(image.pixels),
        })
        .map_err(failed)?;
    Ok("Copiada; deixe aberto até colar".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_keeps_every_pixel_and_declares_srgb() {
        let mut image = Image::new(UVec2::new(3, 2));
        image.write_row(UVec2::new(1, 1), &[200, 150, 100, 128, 1, 2, 3, 255]);
        let mut bytes = Vec::new();
        image.write_png(&mut bytes).unwrap();

        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert!(reader.info().srgb.is_some());
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(pixels, image.pixels);
    }

    #[test]
    fn a_set_shares_one_free_name_and_never_replaces_a_file() {
        let folder = std::env::temp_dir().join(format!("kamae-set-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let images = Version::ALL.map(|version| (version, vec![version as u8]));
        let first = save_set(&folder.join("pose.PNG"), &images);
        std::fs::remove_file(folder.join("pose-tela.png")).unwrap();
        let second = save_set(&folder.join("pose"), &images[1..]);
        let read = |name: &str| std::fs::read(folder.join(name));
        let (kept, added) = (read("pose-normais.png"), read("pose-2-normais.png"));
        let count = std::fs::read_dir(&folder).unwrap().count();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(first.unwrap(), "6 imagens salvas: pose-…");
        assert_eq!(second.unwrap(), "5 imagens salvas: pose-2-…");
        assert_eq!(kept.unwrap(), added.unwrap());
        assert_eq!(count, 10);
    }
}
