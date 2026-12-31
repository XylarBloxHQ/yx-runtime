use super::*;

const TYPES: &[(&str, &str, &str, &str)] = &[
    ("public.data", "", "application/octet-stream", "public.item"),
    ("public.content", "", "", ""),
    ("public.item", "", "", ""),
    ("public.composite-content", "", "", "public.content"),
    ("public.archive", "", "", ""),
    ("public.directory", "", "", "public.item"),
    ("public.folder", "", "", "public.directory"),
    ("public.image", "", "", "public.data public.content"),
    (
        "public.audiovisual-content",
        "",
        "",
        "public.data public.content",
    ),
    ("public.movie", "", "", "public.audiovisual-content"),
    ("public.video", "", "", "public.movie"),
    ("public.audio", "", "", "public.audiovisual-content"),
    ("public.png", "png", "image/png", "public.image"),
    ("public.jpeg", "jpg jpeg jpe", "image/jpeg", "public.image"),
    ("com.compuserve.gif", "gif", "image/gif", "public.image"),
    ("public.tiff", "tiff tif", "image/tiff", "public.image"),
    ("com.microsoft.bmp", "bmp dib", "image/bmp", "public.image"),
    (
        "com.microsoft.ico",
        "ico",
        "image/vnd.microsoft.icon",
        "public.image",
    ),
    ("com.apple.icns", "icns", "", "public.image"),
    ("public.heic", "heic", "image/heic", "public.image"),
    ("public.heif", "heif", "image/heif", "public.image"),
    ("org.webmproject.webp", "webp", "image/webp", "public.image"),
    (
        "com.truevision.tga-image",
        "tga",
        "image/targa",
        "public.image",
    ),
    (
        "com.adobe.photoshop-image",
        "psd",
        "image/vnd.adobe.photoshop",
        "public.image",
    ),
    (
        "public.svg-image",
        "svg svgz",
        "image/svg+xml",
        "public.image public.xml",
    ),
    (
        "com.apple.quicktime-movie",
        "mov qt",
        "video/quicktime",
        "public.movie",
    ),
    ("public.mpeg-4", "mp4 mpg4", "video/mp4", "public.movie"),
    ("com.apple.m4v-video", "m4v", "video/x-m4v", "public.movie"),
    (
        "public.mpeg",
        "mpg mpeg mpe m15 m75",
        "video/mpeg",
        "public.movie",
    ),
    ("public.avi", "avi vfw", "video/avi", "public.movie"),
    ("public.3gpp", "3gp 3gpp", "video/3gpp", "public.movie"),
    (
        "com.microsoft.windows-media-wmv",
        "wmv",
        "video/x-ms-wmv",
        "public.movie",
    ),
    ("org.webmproject.webm", "webm", "video/webm", "public.movie"),
    ("public.mp3", "mp3 mpga", "audio/mpeg", "public.audio"),
    ("public.mpeg-4-audio", "m4a", "audio/mp4", "public.audio"),
    (
        "com.microsoft.waveform-audio",
        "wav wave bwf",
        "audio/vnd.wave",
        "public.audio",
    ),
    (
        "public.aiff-audio",
        "aiff aif",
        "audio/aiff",
        "public.audio",
    ),
    ("org.xiph.ogg-audio", "ogg oga", "audio/ogg", "public.audio"),
    ("org.xiph.flac", "flac", "audio/flac", "public.audio"),
    ("public.text", "", "", "public.data public.content"),
    ("public.plain-text", "txt text", "text/plain", "public.text"),
    (
        "public.html",
        "html htm shtml shtm",
        "text/html",
        "public.text",
    ),
    ("public.xml", "xml", "application/xml", "public.text"),
    ("public.json", "json", "application/json", "public.text"),
    ("public.rtf", "rtf", "text/rtf", "public.text"),
    ("com.apple.property-list", "plist", "", "public.data"),
    (
        "com.adobe.pdf",
        "pdf",
        "application/pdf",
        "public.data public.composite-content",
    ),
    (
        "public.zip-archive",
        "zip",
        "application/zip",
        "public.data public.archive",
    ),
];

fn conforms(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
        || TYPES
            .iter()
            .find(|t| t.0.eq_ignore_ascii_case(a))
            .is_some_and(|t| t.3.split(' ').any(|p| !p.is_empty() && conforms(p, b)))
}

crate::apis_c! {
    fn UTTypeConformsTo(a: Id, b: Id) -> bool {
        a != 0 && b != 0 && conforms(&text(a), &text(b))
    }

    fn UTTypeEqual(a: Id, b: Id) -> bool {
        a == b || a != 0 && b != 0 && text(a).eq_ignore_ascii_case(&text(b))
    }

    fn UTTypeCreatePreferredIdentifierForTag(class: Id, tag: Id, parent: Id) -> Id {
        if class == 0 || tag == 0 {
            return 0;
        }
        let (c, t) = (text(class), text(tag).to_lowercase());
        let ending = c == "public.filename-extension";
        if !ending && c != "public.mime-type" {
            return 0;
        }
        let path = if parent == 0 {
            String::new()
        } else {
            text(parent)
        };
        let hit = TYPES
            .iter()
            .find(|x| {
                if ending {
                    !t.is_empty() && x.1.split(' ').any(|e| e == t)
                } else {
                    !t.is_empty() && x.2 == t
                }
            })
            .filter(|x| path.is_empty() || conforms(x.0, &path));

        objc_retain(match hit {
            Some(x) => string(x.0),
            None => string(&format!("dyn.yx.{t}")),
        })
    }

    fn UTTypeCopyPreferredTagWithClass(id: Id, class: Id) -> Id {
        if id == 0 || class == 0 {
            return 0;
        }
        let (i, c) = (text(id), text(class));
        TYPES
            .iter()
            .find(|t| t.0.eq_ignore_ascii_case(&i))
            .map(|t| match c.as_str() {
                "public.filename-extension" => t.1.split(' ').next().unwrap(),
                "public.mime-type" => t.2,
                _ => "",
            })
            .filter(|s| !s.is_empty())
            .map_or(0, |s| objc_retain(string(s)))
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kUTTagClassFilenameExtension=public.filename-extension \
         kUTTagClassMIMEType=public.mime-type kUTTypeImage=public.image kUTTypeMovie=public.movie \
         kUTTypeVideo=public.video kUTTypeAudio=public.audio kUTTypePNG=public.png \
         kUTTypeJPEG=public.jpeg kUTTypeGIF=com.compuserve.gif kUTTypeTIFF=public.tiff \
         kUTTypeData=public.data kUTTypePlainText=public.plain-text",
    );
}
