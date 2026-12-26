//! ConPTY toggles Win32 input mode in the output stream. Ghostty tracks
//! Kitty input, which takes precedence while both are enabled.

const ENABLE: &[u8] = b"\x1b[?9001h";
const DISABLE: &[u8] = b"\x1b[?9001l";
const KEEP: usize = ENABLE.len() - 1;

#[derive(Default)]
pub(super) struct InputMode {
    pub(super) on: bool,
    tail: [u8; KEEP],
}

impl InputMode {
    pub(super) fn watch(&mut self, bytes: &[u8]) {
        // Only a prefix of this write can complete an earlier request.
        let mut seam = [0; KEEP * 2];
        let len = bytes.len().min(KEEP);
        seam[..KEEP].copy_from_slice(&self.tail);
        seam[KEEP..KEEP + len].copy_from_slice(&bytes[..len]);
        if let Some(on) = latest(bytes).or_else(|| latest(&seam[..KEEP + len])) {
            self.on = on;
        }
        let end = if bytes.len() >= KEEP {
            bytes
        } else {
            &seam[..KEEP + len]
        };
        self.tail.copy_from_slice(&end[end.len() - KEEP..]);
    }
}

fn latest(bytes: &[u8]) -> Option<bool> {
    bytes
        .windows(ENABLE.len())
        .rev()
        .find_map(|request| match request {
            ENABLE => Some(true),
            DISABLE => Some(false),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn most_recent_request_wins_across_every_frame_boundary() {
        let output = [ENABLE, b"output", DISABLE, b"again", ENABLE].concat();
        for split in 0..=output.len() {
            let mut mode = InputMode::default();
            mode.watch(&output[..split]);
            mode.watch(&[]);
            mode.watch(&output[split..]);
            assert!(mode.on, "split {split}");
            for byte in DISABLE {
                mode.watch(&[*byte]);
            }
            assert!(!mode.on);
        }
    }
}
