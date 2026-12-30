use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};

use crate::core::document::Document;

const LARGEST_PHOTO: u32 = 2048;

#[derive(Debug)]
pub enum Job {
    Save(Box<Document>),
    Open,
    OpenPhoto,
    PastePhoto,
}

#[derive(Debug)]
pub enum Outcome {
    Message(String),
    Failed(String),
    Opened(Box<Document>, String),
    Photo(Photo),
}

pub struct Photo {
    pub size: [usize; 2],
    pub pixels: Vec<u8>,
    pub name: String,
}

impl std::fmt::Debug for Photo {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} {:?}", self.name, self.size)
    }
}

pub fn perform(job: Job) -> Outcome {
    match job {
        Job::Save(document) => save_with_dialog(&document),
        Job::Open => open_with_dialog(),
        Job::OpenPhoto => open_photo_with_dialog(),
        Job::PastePhoto => paste_photo(),
    }
}

fn dialog(title: &str) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Pose do Kamae", &["json"])
}

fn save_with_dialog(document: &Document) -> Outcome {
    let chosen = dialog("Salvar pose").set_file_name("pose.json").save_file();
    let Some(chosen) = chosen else {
        return Outcome::Message("Nenhum arquivo escolhido.".to_owned());
    };
    let saved = destination(&chosen, "json").and_then(|path| {
        save(document, &path)?;
        Ok(path)
    });
    match saved {
        Ok(path) => Outcome::Message(format!("Salvo: {}", name(&path))),
        Err(error) => Outcome::Failed(format!("Não foi possível salvar: {error}")),
    }
}

fn open_with_dialog() -> Outcome {
    let Some(path) = dialog("Abrir pose").pick_file() else {
        return Outcome::Message("Nenhum arquivo escolhido.".to_owned());
    };
    match open(&path) {
        Ok(document) => Outcome::Opened(Box::new(document), format!("Aberto: {}", name(&path))),
        Err(error) => Outcome::Failed(format!("Não foi possível abrir: {error}")),
    }
}

fn open_photo_with_dialog() -> Outcome {
    let chosen = rfd::FileDialog::new()
        .set_title("Abrir imagem de referência")
        .add_filter("Imagens", &["png", "jpg", "jpeg", "webp"])
        .pick_file();
    let Some(path) = chosen else {
        return Outcome::Message("Nenhum arquivo escolhido.".to_owned());
    };
    match read_photo(&path) {
        Ok(photo) => Outcome::Photo(photo),
        Err(error) => Outcome::Failed(format!("Não foi possível abrir a imagem: {error}")),
    }
}

fn paste_photo() -> Outcome {
    let copied = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_image());
    let photo = copied.ok().and_then(|image| {
        let (width, height) = (image.width as u32, image.height as u32);
        RgbaImage::from_raw(width, height, image.bytes.into_owned())
    });
    match photo {
        Some(photo) => Outcome::Photo(fitted(photo.into(), "Imagem colada".to_owned())),
        None => Outcome::Failed("Nenhuma imagem copiada para colar.".to_owned()),
    }
}

fn read_photo(path: &Path) -> Result<Photo, String> {
    let read = || -> image::ImageResult<DynamicImage> {
        let reader = ImageReader::open(path)?.with_guessed_format()?;
        let mut decoder = reader.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut photo = DynamicImage::from_decoder(decoder)?;
        photo.apply_orientation(orientation);
        Ok(photo)
    };
    let photo = read().map_err(|error| error.to_string())?;
    Ok(fitted(photo, name(path)))
}

fn fitted(photo: DynamicImage, name: String) -> Photo {
    let photo = match photo.width().max(photo.height()) > LARGEST_PHOTO {
        true => photo.thumbnail(LARGEST_PHOTO, LARGEST_PHOTO),
        false => photo,
    };
    let photo = photo.into_rgba8();
    Photo {
        size: [photo.width() as usize, photo.height() as usize],
        pixels: photo.into_raw(),
        name,
    }
}

fn save(document: &Document, path: &Path) -> Result<(), String> {
    std::fs::write(path, document.to_json()?).map_err(|error| error.to_string())
}

fn open(path: &Path) -> Result<Document, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    Document::from_json(&text)
}

pub fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub fn destination(chosen: &Path, extension: &str) -> Result<PathBuf, String> {
    let has_extension = chosen
        .extension()
        .is_some_and(|current| current.eq_ignore_ascii_case(extension));
    if has_extension {
        return Ok(chosen.to_owned());
    }
    let mut full = chosen.as_os_str().to_owned();
    full.push(".");
    full.push(extension);
    let path = PathBuf::from(full);
    if path.exists() {
        return Err(format!("{} já existe", name(&path)));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::OrbitCamera;
    use crate::core::light::Light;
    use crate::core::studio::Studio;

    #[test]
    fn missing_extension_is_added_without_losing_the_name() {
        let named = |chosen: &str, extension| destination(Path::new(chosen), extension).unwrap();
        assert_eq!(named("a/pose.PNG", "png"), Path::new("a/pose.PNG"));
        assert_eq!(named("a/pose", "json"), Path::new("a/pose.json"));
        assert_eq!(named("pose.v2", "png"), Path::new("pose.v2.png"));
    }

    #[test]
    fn photos_open_in_the_common_formats_and_large_ones_shrink() {
        let folder = std::env::temp_dir().join(format!("kamae-photo-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let photo = image::RgbImage::from_pixel(3000, 1500, image::Rgb([200, 40, 40]));
        let read = |ending: &str| {
            let path = folder.join(ending);
            photo.save(&path).unwrap();
            read_photo(&path)
        };
        let photos = ["a.png", "b.jpg", "c.webp"].map(read);
        std::fs::write(folder.join("d.png"), "texto").unwrap();
        let broken = read_photo(&folder.join("d.png"));
        std::fs::remove_dir_all(&folder).unwrap();
        for photo in photos {
            let photo = photo.unwrap();
            assert_eq!(photo.size, [2048, 1024]);
            assert!(photo.pixels[0].abs_diff(200) < 4 && photo.pixels[1].abs_diff(40) < 4);
        }
        assert!(broken.is_err());
    }

    #[test]
    fn files_survive_the_disk_and_are_never_replaced_by_surprise() {
        let folder = std::env::temp_dir().join(format!("kamae-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("pose.json");
        let document = Document {
            studio: Studio::default(),
            camera: OrbitCamera::default(),
            light: Light::default(),
        };
        save(&document, &path).unwrap();
        let opened = open(&path).unwrap();
        let unasked = destination(&folder.join("pose"), "json");
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(opened.studio.figures().len(), 1);
        assert_eq!(opened.camera, document.camera);
        assert!(unasked.unwrap_err().contains("já existe"));
        assert!(open(&path).is_err());
    }
}
