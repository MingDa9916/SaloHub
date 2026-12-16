pub(crate) mod input;
pub(crate) mod xiaomi;

pub(crate) fn virtual_audio_output(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("blackhole") || name.contains("vb-cable") || name.contains("cable input")
}
