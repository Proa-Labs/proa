// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Remove a Nix shell's unrealized output from the snapshot before hashing.
//! Leave the original file and the shared ELF string table untouched.

use object::read::elf::{Dyn as _, ElfFile, FileHeader, ProgramHeader as _};
use object::{elf, pod, Endianness};

use super::SnapshotPaths;

/// A shell prepends its missing output to the store paths. Advance only
/// the loader's string offset to the first installed directory. Changing
/// the string itself could affect other entries that share its suffix.
///
/// An unrecognized layout stays unchanged. The normal snapshot validator
/// still rejects every non-store or missing directory in the staged file.
pub(super) fn remove_shell_prefix(bytes: &mut [u8], paths: SnapshotPaths<'_>) {
    match object::File::parse(&*bytes) {
        Ok(object::File::Elf32(file)) => {
            let endian = file.endian();
            if let Some((offset, value)) = shell_prefix(&file, paths) {
                if let Ok((entry, _)) =
                    pod::from_bytes_mut::<elf::Dyn32<Endianness>>(&mut bytes[offset..])
                {
                    entry.d_val.set(endian, value);
                }
            }
        }
        Ok(object::File::Elf64(file)) => {
            let endian = file.endian();
            if let Some((offset, value)) = shell_prefix(&file, paths) {
                if let Ok((entry, _)) =
                    pod::from_bytes_mut::<elf::Dyn64<Endianness>>(&mut bytes[offset..])
                {
                    entry.d_val.set(endian, u64::from(value));
                }
            }
        }
        _ => {}
    }
}

/// Return the file offset of the one search-path entry and its new value.
/// The dynamic table used by the loader and the section we validate must
/// refer to the same bytes.
fn shell_prefix<Elf: FileHeader>(
    file: &ElfFile<'_, Elf>,
    paths: SnapshotPaths<'_>,
) -> Option<(usize, u32)> {
    let endian = file.endian();
    let data = file.data();
    let sections = file.elf_section_table();
    let (entries, strings) = sections.dynamic(endian, data).ok()??;
    let mut paths_in_table = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| matches!(entry.tag(endian), elf::DT_RPATH | elf::DT_RUNPATH));
    let (index, entry) = paths_in_table.next()?;
    if paths_in_table.next().is_some() {
        return None;
    }
    let strings = sections.strings(endian, data, strings).ok()?;
    let name = std::str::from_utf8(entry.string(endian, strings).ok()?).ok()?;
    let (first, rest) = name.split_once(':')?;
    if rest.is_empty() || !paths.missing_shell_output(first) {
        return None;
    }

    let mut segments = file
        .elf_program_headers()
        .iter()
        .filter(|segment| segment.p_type(endian) == elf::PT_DYNAMIC);
    let segment = segments.next()?;
    let table = segment.dynamic(endian, data).ok()??;
    if segments.next().is_some() || !std::ptr::eq(entry, table.get(index)?) {
        return None;
    }
    let start = usize::try_from(segment.p_offset(endian).into()).ok()?;
    let offset = start.checked_add(index.checked_mul(std::mem::size_of::<Elf::Dyn>())?)?;
    let value = entry
        .val32(endian)?
        .checked_add(u32::try_from(first.len() + 1).ok()?)?;
    Some((offset, value))
}
