use midir::{MidiOutput, MidiOutputConnection};
use std::collections::VecDeque;

use crate::dsp::theory::midi_to_note_name;

#[derive(Debug, Clone)]
pub struct MidiPortInfo {
    pub name: String,
    pub is_wavetable: bool,
}

pub struct MidiEngine {
    ports: Vec<MidiPortInfo>,
    connected_name: Option<String>,
    conn: Option<MidiOutputConnection>,
    last_error: Option<String>,
    log: VecDeque<String>,
}

impl MidiEngine {
    pub fn new() -> Self {
        let mut engine = Self {
            ports: Vec::new(),
            connected_name: None,
            conn: None,
            last_error: None,
            log: VecDeque::with_capacity(40),
        };
        engine.refresh_ports();
        engine
    }

    pub fn refresh_ports(&mut self) {
        self.ports.clear();
        match MidiOutput::new("VoxMIDI-Enumerator") {
            Ok(midi_out) => {
                for port in midi_out.ports().iter() {
                    if let Ok(name) = midi_out.port_name(port) {
                        let is_wavetable = name.to_lowercase().contains("microsoft gs wavetable");
                        self.ports.push(MidiPortInfo { name, is_wavetable });
                    }
                }
                self.last_error = None;
            }
            Err(e) => {
                self.last_error = Some(format!("MIDI enum failed: {e}"));
            }
        }
    }

    pub fn ports(&self) -> &[MidiPortInfo] {
        &self.ports
    }

    pub fn connected_name(&self) -> Option<&str> {
        self.connected_name.as_deref()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn has_virtual_port(&self) -> bool {
        self.ports.iter().any(|p| !p.is_wavetable)
    }

    pub fn log_entries(&self) -> &VecDeque<String> {
        &self.log
    }

    fn push_log(&mut self, msg: String) {
        if self.log.len() >= 32 {
            self.log.pop_front();
        }
        self.log.push_back(msg);
    }

    pub fn connect_preferred(&mut self, preferred: Option<&str>) {
        self.refresh_ports();
        if let Some(pref) = preferred {
            if self.ports.iter().any(|p| p.name == pref) {
                let _ = self.connect_by_name(pref);
                return;
            }
        }
        // Prefer any non-Wavetable (virtual/loopback/hardware) port first
        if let Some(virt) = self.ports.iter().find(|p| !p.is_wavetable).cloned() {
            let _ = self.connect_by_name(&virt.name);
        } else if let Some(first) = self.ports.first().cloned() {
            let _ = self.connect_by_name(&first.name);
        }
    }

    pub fn connect_by_name(&mut self, name: &str) -> Result<(), String> {
        self.conn = None;
        self.connected_name = None;

        let midi_out = MidiOutput::new("VoxMIDI").map_err(|e| format!("MIDI init error: {e}"))?;
        let ports = midi_out.ports();
        let found = ports
            .into_iter()
            .find(|p| midi_out.port_name(p).ok().as_deref() == Some(name))
            .ok_or_else(|| format!("MIDI port not found: {name}"))?;

        let conn = midi_out
            .connect(&found, "VoxMIDI-Out")
            .map_err(|e| format!("MIDI connect error ({name}): {e}"))?;

        self.conn = Some(conn);
        self.connected_name = Some(name.to_string());
        self.last_error = None;
        self.push_log(format!("Connected MIDI -> {name}"));
        Ok(())
    }

    pub fn send_raw(&mut self, bytes: &[u8]) {
        if let Some(conn) = self.conn.as_mut() {
            if let Err(e) = conn.send(bytes) {
                self.last_error = Some(format!("MIDI send error: {e}"));
            }
        }
    }

    pub fn send_note_on(&mut self, channel: u8, note: u8, velocity: u8) {
        let ch = channel & 0x0F;
        let n = note & 0x7F;
        let v = velocity.clamp(1, 127);
        self.send_raw(&[0x90 | ch, n, v]);
        self.push_log(format!(
            "Ch{} NoteOn  {} ({n}) vel={v}",
            ch + 1,
            midi_to_note_name(n)
        ));
    }

    pub fn send_note_off(&mut self, channel: u8, note: u8) {
        let ch = channel & 0x0F;
        let n = note & 0x7F;
        self.send_raw(&[0x80 | ch, n, 0]);
        self.push_log(format!(
            "Ch{} NoteOff {} ({n})",
            ch + 1,
            midi_to_note_name(n)
        ));
    }

    pub fn send_pitch_bend(&mut self, channel: u8, value: u16) {
        let ch = channel & 0x0F;
        let clamped = value.min(16383);
        let lsb = (clamped & 0x7F) as u8;
        let msb = ((clamped >> 7) & 0x7F) as u8;
        self.send_raw(&[0xE0 | ch, lsb, msb]);
    }

    pub fn send_cc(&mut self, channel: u8, cc: u8, value: u8) {
        let ch = channel & 0x0F;
        self.send_raw(&[0xB0 | ch, cc & 0x7F, value & 0x7F]);
    }

    pub fn panic(&mut self) {
        for ch in 0..16u8 {
            self.send_raw(&[0xB0 | ch, 123, 0]); // All Notes Off
            self.send_raw(&[0xB0 | ch, 120, 0]); // All Sound Off
            self.send_raw(&[0xE0 | ch, 0x00, 0x40]); // Center Pitch Bend (8192)
        }
        self.push_log("PANIC: All Notes Off sent (Ch 1-16)".to_string());
    }
}
