use anyhow::{Context, Result, bail};
use dnafx::frame::{Decoded, Message};
use dnafx::preset::Preset;
use dnafx::protocol::{self, Event};
use dnafx::usb::Pedal;
use std::path::Path;
use std::time::Duration;

const USAGE: &str = "usage: dnafx <command>
  list                     list presets on the pedal
  show <slot>              show one preset's blocks and parameters
  select <slot>            switch the active preset
  current                  show the pedal's working memory (active preset with edits)
  backup <file.json>       save all raw preset records and user slot names
  export <dir>             save every preset as an official editor .phb file
  slots                    list user amp/cab slots (custom IRs)
  live-test                change and restore AMP GAIN live (nothing saved)
  copy <from> <to>         store preset <from> in user slot <to> (151-200), verified
  restore <backup> <slot>  write one slot back from a backup file, verified
  ir import <1-10> <file.wav> [name]
                           upload a cabinet IR into a custom CAB slot (512 samples, 44.1 kHz)
  ir delete <1-10>         clear a custom CAB slot
  ir export <dir>          save every used custom CAB slot as a 24-bit WAV
  diff <a> <b>             compare two presets; each is a slot on the pedal (13),
                           a .phb file or backup.json:13
  raw <cmd> [args]         send a raw request (hex) and print the replies
  listen                   print everything the pedal sends";

fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_hex(s: &str) -> Result<Vec<u8>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).context("bad hex"))
        .collect()
}

fn print_raw(msgs: &[Decoded]) {
    for m in msgs {
        let (tag, m) = match m {
            Decoded::Message(m) => ("", m),
            Decoded::BadCrc(m) => (" (bad crc)", m),
        };
        println!(
            "<- cmd {:#04x} len {}{tag}: {}",
            m.cmd,
            m.args.len(),
            hex(&m.args)
        );
    }
}

fn slot_arg(args: &[String]) -> Result<u8> {
    let n: u8 = args
        .get(1)
        .context("slot missing")?
        .parse()
        .context("slot must be 1-200")?;
    if !(1..=200).contains(&n) {
        bail!("slot must be 1-200");
    }
    Ok(n)
}

fn show(p: &Preset) {
    println!("{:03} {}", p.slot, p.name);
    for (i, b) in p.blocks.iter().enumerate() {
        let (def, effect) = b.def(i);
        let Some(effect) = effect else { continue };
        let params: Vec<String> = effect
            .params
            .iter()
            .map(|d| format!("{} {}", d.name, d.format(b.params[d.slot])))
            .collect();
        println!(
            "  {:3} {:8} {:16} {}",
            if b.on { "on" } else { "off" },
            def.name,
            effect.name,
            params.join(", ")
        );
    }
}

fn events(pedal: &mut Pedal, msg: &Message) -> Result<Vec<Event>> {
    Ok(pedal
        .request(msg, Duration::from_millis(400))?
        .into_iter()
        .map(|d| {
            let (Decoded::Message(m) | Decoded::BadCrc(m)) = d;
            Event::parse(m)
        })
        .collect())
}

fn current(pedal: &mut Pedal) -> Result<Preset> {
    events(pedal, &protocol::get_current())?
        .into_iter()
        .find_map(|e| {
            if let Event::Current(p) = e {
                Some(p)
            } else {
                None
            }
        })
        .context("pedal sent no current preset")
}

fn read_slot(pedal: &mut Pedal, slot: u8) -> Result<Preset> {
    events(pedal, &protocol::get_preset(slot))?
        .into_iter()
        .find_map(|e| {
            if let Event::Preset(p) = e {
                Some(p)
            } else {
                None
            }
        })
        .with_context(|| format!("pedal sent no record for P{slot:03}"))
}

/// Writes a preset and checks it by reading the slot back.
fn write_verified(pedal: &mut Pedal, preset: &Preset) -> Result<()> {
    let msg = protocol::write_preset(preset)?;
    let ok = events(pedal, &msg)?.contains(&Event::WriteOk);
    let back = read_slot(pedal, preset.slot)?;
    if back.to_bytes() != preset.to_bytes() {
        bail!("P{:03} read back differs (write ack: {ok})", preset.slot);
    }
    println!(
        "P{:03} written and verified ({}), write ack: {ok}",
        preset.slot, preset.name
    );
    Ok(())
}

/// A preset from a slot on the pedal ("13"), a .phb file or "backup.json:13".
fn load_preset(spec: &str, pedal: &mut Option<Pedal>) -> Result<Preset> {
    if let Ok(slot) = spec.parse::<u8>() {
        if pedal.is_none() {
            *pedal = Some(Pedal::open()?);
        }
        return read_slot(pedal.as_mut().expect("opened above"), slot);
    }
    if let Some((file, slot)) = spec.rsplit_once(':')
        && let Ok(slot) = slot.parse::<u8>()
    {
        let doc = serde_json::from_str(&std::fs::read_to_string(file)?)?;
        return dnafx::backup::presets(&doc)
            .map_err(anyhow::Error::msg)?
            .into_iter()
            .find(|p| p.slot == slot)
            .with_context(|| format!("P{slot:03} not in {file}"));
    }
    let phb = serde_json::from_str(&std::fs::read_to_string(spec)?)?;
    Ok(Preset::from_phb(&phb, &Preset::empty(0))?)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list") => {
            let mut pedal = Pedal::open()?;
            for p in pedal.read_presets()?.presets {
                let amp = p.blocks[2].def(2).1.map_or("?", |e| e.name.as_str());
                println!("{:03} {:14}  {amp}", p.slot, p.name);
            }
        }
        Some("show") => {
            let slot = slot_arg(&args)?;
            let mut pedal = Pedal::open()?;
            let snap = pedal.read_presets()?;
            show(
                snap.presets
                    .iter()
                    .find(|p| p.slot == slot)
                    .context("preset not found")?,
            );
        }
        Some("select") => {
            let mut pedal = Pedal::open()?;
            pedal.identify()?;
            let replies = pedal.request(
                &dnafx::protocol::select_preset(slot_arg(&args)?),
                Duration::from_millis(300),
            )?;
            print_raw(&replies);
        }
        Some("current") => {
            let mut pedal = Pedal::open()?;
            pedal.identify()?;
            for d in pedal.request(&dnafx::protocol::get_current(), Duration::from_millis(300))? {
                let (Decoded::Message(m) | Decoded::BadCrc(m)) = d;
                match dnafx::protocol::Event::parse(m) {
                    dnafx::protocol::Event::Current(p) => show(&p),
                    other => println!("{other:?}"),
                }
            }
        }
        Some("slots") => {
            for (i, name) in Pedal::open()?.read_user_slots()?.iter().enumerate() {
                println!("{:2} {name}", i + 1);
            }
        }
        Some("ir") if args.get(1).map(String::as_str) == Some("export") => {
            let dir = Path::new(args.get(2).context(USAGE)?);
            std::fs::create_dir_all(dir)?;
            for (i, (name, samples)) in Pedal::open()?.read_ir_bank()?.iter().enumerate() {
                if name == "EMPTY" || samples.iter().all(|&s| s == 0) {
                    continue;
                }
                let safe: String = name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || " -_".contains(c) {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let file = dir.join(format!("cab{:02} {safe}.wav", i + 1));
                std::fs::write(&file, dnafx::ir::to_wav(samples))?;
                println!("{}", file.display());
            }
        }
        Some("ir") => {
            let slot: u8 = args
                .get(2)
                .context(USAGE)?
                .parse()
                .context("slot must be 1-10")?;
            let mut pedal = Pedal::open()?;
            let before = pedal.read_user_slots()?;
            match args.get(1).map(String::as_str) {
                Some("import") => {
                    let file = args.get(3).context(USAGE)?;
                    let samples = dnafx::ir::from_wav(&std::fs::read(file)?)?;
                    let name = args.get(4).cloned().unwrap_or_else(|| {
                        Path::new(file)
                            .file_stem()
                            .map_or("IR".into(), |s| s.to_string_lossy().into_owned())
                    });
                    pedal.upload_ir(slot, &name, &samples)?;
                }
                Some("delete") => pedal.delete_ir(slot)?,
                _ => bail!(USAGE),
            }
            std::thread::sleep(Duration::from_millis(500));
            let after = pedal.read_user_slots()?;
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                if a != b {
                    println!("slot list entry {}: {a} -> {b}", i + 1);
                }
            }
            println!("done");
        }
        Some("backup") => {
            let file = args.get(1).context("file missing")?;
            let mut pedal = Pedal::open()?;
            let snap = pedal.read_presets()?;
            if snap.presets.len() != dnafx::preset::PRESET_COUNT {
                bail!(
                    "only got {} of 200 presets, not writing a partial backup",
                    snap.presets.len()
                );
            }
            let user_slots = pedal.read_user_slots()?;
            let doc = dnafx::backup::to_json(&pedal.product, &user_slots, &snap.raw);
            std::fs::write(file, serde_json::to_string_pretty(&doc)?)?;
            println!("saved {} presets to {file}", snap.presets.len());
        }
        Some("export") => {
            let dir = Path::new(args.get(1).context("dir missing")?);
            std::fs::create_dir_all(dir)?;
            for p in Pedal::open()?.read_presets()?.presets {
                let safe: String = p
                    .name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == ' ' || c == '-' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let path = dir.join(format!("{:03} {}.phb", p.slot, safe.trim()));
                std::fs::write(&path, serde_json::to_string_pretty(&p.to_phb())?)?;
            }
            println!("exported to {}", dir.display());
        }
        // Live edit round trip on the working memory, nothing saved.
        Some("live-test") => {
            let mut pedal = Pedal::open()?;
            pedal.identify()?;
            let before = current(&mut pedal)?;
            let amp = &before.blocks[2];
            let mut edited = amp.clone();
            edited.params[0] = if amp.params[0] >= 50 {
                amp.params[0] - 10
            } else {
                amp.params[0] + 10
            };
            pedal.send(&protocol::set_block(2, &edited))?;
            std::thread::sleep(Duration::from_millis(100));
            let during = current(&mut pedal)?;
            pedal.send(&protocol::set_block(2, amp))?;
            std::thread::sleep(Duration::from_millis(100));
            let after = current(&mut pedal)?;
            println!(
                "P{:03} AMP GAIN: before {}, sent {}, pedal now {}, restored {}",
                before.slot,
                amp.params[0],
                edited.params[0],
                during.blocks[2].params[0],
                after.blocks[2].params[0]
            );
            if during.blocks[2] != edited || after.blocks != before.blocks {
                bail!("live edit not applied as expected");
            }
            println!("live edit works");
        }
        // copy <from> <to>: store preset <from> into user slot <to>
        Some("copy") => {
            let from = slot_arg(&args)?;
            let to = slot_arg(&args[1..])?;
            let mut pedal = Pedal::open()?;
            pedal.identify()?;
            let mut p = read_slot(&mut pedal, from)?;
            p.slot = to;
            write_verified(&mut pedal, &p)?;
        }
        // restore <backup.json> <slot>
        Some("restore") => {
            let file = args.get(1).context("backup file missing")?;
            let slot = slot_arg(&args[1..])?;
            let doc = serde_json::from_str(&std::fs::read_to_string(file)?)?;
            let presets = dnafx::backup::presets(&doc).map_err(anyhow::Error::msg)?;
            let p = presets
                .into_iter()
                .find(|p| p.slot == slot)
                .context("slot not in backup")?;
            let mut pedal = Pedal::open()?;
            pedal.identify()?;
            write_verified(&mut pedal, &p)?;
        }
        Some("diff") => {
            let [a, b] = [1, 2].map(|i| args.get(i).context(USAGE));
            let mut pedal = None;
            let (a, b) = (load_preset(a?, &mut pedal)?, load_preset(b?, &mut pedal)?);
            let lines = a.diff(&b);
            if lines.is_empty() {
                println!("same sound");
            }
            for line in lines {
                println!("{line}");
            }
        }
        Some("raw") => {
            let cmd = parse_hex(args.get(1).context("cmd missing")?)?[0];
            let rest = parse_hex(args.get(2).map(String::as_str).unwrap_or(""))?;
            let mut pedal = Pedal::open()?;
            let msg = Message::new(cmd, rest);
            println!("-> {}", hex(&msg.encode()));
            pedal.send(&msg)?;
            print_raw(&pedal.collect(Duration::from_millis(400), |r| {
                eprintln!("   raw {}", hex(r))
            })?);
        }
        Some("listen") => {
            let mut pedal = Pedal::open()?;
            // The pedal reports changes once an editor has said hello.
            pedal.identify()?;
            println!("{}: listening, Ctrl-C to stop", pedal.product);
            let start = std::time::Instant::now();
            loop {
                let msgs = pedal.collect(Duration::from_millis(200), |_| {})?;
                if !msgs.is_empty() {
                    print!("[{:7.2}s] ", start.elapsed().as_secs_f32());
                    print_raw(&msgs);
                }
            }
        }
        _ => bail!(USAGE),
    }
    Ok(())
}
