use object::{
    Architecture, BinaryFormat, Endianness, RelocationFlags, SectionKind,
    write::{Object, Relocation},
};
use std::{env, fs, path::PathBuf};

// Build a PE resource tree directly so the self-contained GNU toolchain needs no windres.
fn directory(data: &mut Vec<u8>, ids: impl Iterator<Item = u32> + ExactSizeIterator) -> usize {
    data.extend([0; 14]);
    data.extend((ids.len() as u16).to_le_bytes());
    let entries = data.len();
    for id in ids {
        data.extend(id.to_le_bytes());
        data.extend([0; 4]);
    }
    entries
}

fn point_here(data: &mut [u8], offset: usize, is_dir: bool) {
    let value = data.len() as u32 | ((is_dir as u32) << 31);
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn main() {
    println!("cargo:rerun-if-changed=src/gui/cart.ico");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => Architecture::X86_64,
        "x86" => Architecture::I386,
        "aarch64" => Architecture::Aarch64,
        _ => return,
    };
    let ico = include_bytes!("src/gui/cart.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut group = ico[..6].to_vec();
    let mut images = Vec::new();
    for (i, entry) in ico[6..6 + 16 * count].chunks_exact(16).enumerate() {
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        images.push(&ico[start..start + size]);
        // GRPICONDIRENTRY replaces the ICO file offset with a resource ID.
        group.extend(&entry[..12]);
        group.extend(((i + 1) as u16).to_le_bytes());
    }
    let mut obj = Object::new(BinaryFormat::Coff, arch, Endianness::Little);
    let section = obj.add_section(vec![], b".rsrc".to_vec(), SectionKind::ReadOnlyData);
    let symbol = obj.section_symbol(section);
    let mut data = Vec::new();
    let types = directory(&mut data, [3, 14].into_iter()); // RT_ICON, RT_GROUP_ICON
    let mut relocations = Vec::new();
    for (kind, items) in [images.as_slice(), &[group.as_slice()]]
        .into_iter()
        .enumerate()
    {
        point_here(&mut data, types + kind * 8 + 4, true);
        let names = directory(&mut data, 1..items.len() as u32 + 1);
        for (i, bytes) in items.iter().enumerate() {
            point_here(&mut data, names + i * 8 + 4, true);
            let lang = directory(&mut data, std::iter::once(0));
            point_here(&mut data, lang + 4, false);
            let offset = data.len();
            relocations.push(offset);
            data.extend([0; 4]);
            data.extend((bytes.len() as u32).to_le_bytes());
            data.extend([0; 8]);
            data.extend_from_slice(bytes);
            data.resize(data.len().next_multiple_of(4), 0);
        }
    }
    obj.set_section_data(section, data, 4);
    for offset in relocations {
        obj.add_relocation(
            section,
            Relocation {
                offset: offset as u64,
                symbol,
                addend: (offset + 16) as i64,
                flags: RelocationFlags::Generic {
                    kind: object::RelocationKind::ImageOffset,
                    encoding: object::RelocationEncoding::Generic,
                    size: 32,
                },
            },
        )
        .unwrap();
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cart-icon.obj");
    fs::write(&out, obj.write().unwrap()).unwrap();
    println!("cargo:rustc-link-arg-bin=cart-gui={}", out.display());
}
