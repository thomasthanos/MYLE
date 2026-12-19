use super::inventory;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, IWICPalette,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IBindCtx,
};
use windows::Win32::UI::Shell::{
    ExtractIconExW, SHFILEINFOW, SHGFI_ICON, SHGFI_PIDL, SHGetFileInfoW, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{HSTRING, PCWSTR};

#[derive(Clone, Debug)]
pub enum Source {
    File { path: PathBuf, index: i32 },
    Package(String),
    DeviceClass(u128),
    SteamJpeg(PathBuf),
}

impl Source {
    pub fn package(id: String) -> Option<Self> {
        let (family, app) = id.split_once('!')?;
        let valid = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        (id.len() < 256 && valid(family) && valid(app)).then_some(Self::Package(id))
    }

    pub fn read(&self) -> Option<String> {
        use std::io::Read;
        let _com = crate::disk_analyzer::delete::Com::init();
        let icon = match self {
            Self::File { path, index } => file_icon(path, *index).or_else(|| {
                if *index == 0 {
                    None
                } else {
                    file_icon(path, 0)
                }
            }),
            Self::Package(id) => package_icon(id),
            Self::DeviceClass(guid) => device_class_icon(*guid),
            Self::SteamJpeg(path) => {
                const LIMIT: u64 = 128 * 1024;
                inventory::plain_path(path).ok()?;
                let mut bytes = Vec::new();
                std::fs::File::open(path).ok()?.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
                return (bytes.len() as u64 <= LIMIT && bytes.starts_with(&[0xFF, 0xD8, 0xFF]))
                    .then(|| format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)));
            }
        }?;
        let png = rgba_png(&icon)?;
        Some(format!("data:image/png;base64,{}", STANDARD.encode(png)))
    }
}

fn device_class_icon(guid: u128) -> Option<Icon> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::SetupDiLoadClassIcon;
    let guid = windows_sys::core::GUID::from_u128(guid);
    let mut icon = null_mut();
    if unsafe { SetupDiLoadClassIcon(&guid, &mut icon, null_mut()) } == 0 || icon.is_null() {
        return None;
    }
    Some(Icon(HICON(icon)))
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        // Both Shell APIs below return an icon owned by the caller.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

fn file_icon(path: &Path, index: i32) -> Option<Icon> {
    inventory::plain_path(path).ok()?;
    if !path.is_file() {
        return None;
    }
    let mut icon = HICON::default();
    // The Shell reads icon resources from the file. It does not start the application.
    let _ = unsafe {
        ExtractIconExW(
            &HSTRING::from(path.as_os_str()),
            index,
            Some(&mut icon),
            None,
            1,
        )
    };
    (!icon.is_invalid()).then(|| Icon(icon))
}

fn package_icon(id: &str) -> Option<Icon> {
    let mut pidl = null_mut();
    let name = HSTRING::from(format!(r"shell:AppsFolder\{id}"));
    let mut info = SHFILEINFOW::default();
    // The bounded AppUserModelID comes from Start's installed app inventory.
    // Free the Shell item list even when it does not produce an icon.
    unsafe {
        SHParseDisplayName(&name, None::<&IBindCtx>, &mut pidl, 0, None).ok()?;
        SHGetFileInfoW(
            PCWSTR(pidl.cast()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON,
        );
        CoTaskMemFree(Some(pidl.cast()));
    }
    (!info.hIcon.is_invalid()).then(|| Icon(info.hIcon))
}

fn rgba_png(icon: &Icon) -> Option<Vec<u8>> {
    let (mut width, mut height) = (0, 0);
    // The WIC objects and the source icon are kept alive through the pixel copy.
    let rgba = unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bitmap = factory.CreateBitmapFromHICON(icon.0).ok()?;
        bitmap.GetSize(&mut width, &mut height).ok()?;
        if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
            return None;
        }
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &bitmap,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let mut rgba = vec![0; (width * height * 4) as usize];
        converter.CopyPixels(null(), width * 4, &mut rgba).ok()?;
        rgba
    };
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&rgba).ok()?;
    writer.finish().ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_windows_executable_icon_as_png() {
        let icon = Source::File {
            path: crate::apps::process::explorer(),
            index: 0,
        };
        assert!(
            icon.read()
                .is_some_and(|url| url.starts_with("data:image/png;base64,iVBOR"))
        );
    }
}
