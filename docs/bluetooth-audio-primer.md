# Bluetooth audio primer

A learning doc for the Bluetooth concepts that affect wireless-headset behavior across operating systems. Written for a developer who's new to Bluetooth itself but comfortable with the general idea of protocols, codecs, and profiles.

This complements [glossary.md](glossary.md), which defines the project's own vocabulary. This primer explains the *standards* those terms sit on top of.

## Two radios in one chip: Classic vs LE

Every modern Bluetooth adapter speaks two incompatible radio protocols on the same frequencies:

- **Bluetooth Classic** (also called **BR/EDR** — Basic Rate / Enhanced Data Rate). Legacy. Used by headphones, speakers, car kits, keyboards, mice. Higher throughput, more battery.
- **Bluetooth Low Energy (BLE / LE)**. Introduced in 4.0 (2010). Used by fitness trackers, beacons, modern keyboards, companion-app channels on headphones.

A single device can advertise *both* — your Soundcore headphones expose a Classic MAC for audio and a BLE MAC for the companion app / battery indicator / firmware updates. To the OS they look like two separate paired devices. bondsync's scan sees both, and both need their own pairing keys to be synced.

Each radio has its own pairing primitive:
- Classic pairing produces a **LinkKey** (16 bytes).
- LE pairing produces a **LongTermKey (LTK)** plus optional **IdentityResolvingKey (IRK)** and extras (EDIV, Rand). See [glossary.md](glossary.md) for the field definitions.

## Classic Bluetooth audio: A2DP + HFP (the mutual-exclusion trap)

Classic Bluetooth defines a handful of audio "profiles" — effectively sub-protocols — that describe what a link carries. Two of them matter for headsets:

### A2DP — Advanced Audio Distribution Profile

- **One-way, stereo, high-ish quality.** Host → headset only. No microphone.
- **Codecs it can carry** (negotiated at connect time): SBC (mandatory fallback, OK quality), AAC (iPhones, some Android), aptX / aptX HD (Qualcomm), LDAC (Sony — up to 990 kbps). Codec choice affects bitrate and latency but not the profile.
- **Use cases**: music, YouTube, games — anything you're *listening to*.

### HFP — Hands-Free Profile (plus the near-identical older HSP — Headset Profile)

- **Two-way, mono, low quality.** Host ↔ headset. Includes the microphone.
- **Codecs**: narrowband CVSD at 8 kHz sample rate (sounds like a landline phone) or wideband mSBC at 16 kHz (slightly better; still worse than music). Either way, telephone-grade.
- **Use cases**: phone calls, voice chat, anything that needs the headset mic.

### The trap

**A Classic headset can only be in one profile at a time.** This is a radio-level constraint, not an OS bug. The instant *any app* on the host opens the headset microphone, the OS tears down the A2DP stream and switches the headset to HFP. The audio you were listening to stops; the headset drops to mono 16-kHz telephone quality; a tiny mic icon appears.

Common triggers you might not notice:
- A game that "opens the mic" to check for voice chat, even if you never speak.
- A browser tab preparing a WebRTC call.
- Any VoIP app launching (Discord, Zoom, Viber, Teams).

When the mic-using app closes, the OS *usually* switches back to A2DP, but not always promptly, and some apps hold the HFP link open even when idle.

### AVRCP — Audio/Video Remote Control Profile

Sibling to A2DP. Carries the play/pause/next/volume keys between headset and host. Not relevant to bondsync (no pairing key of its own) but worth knowing it exists — this is why your headphones' track-skip buttons work.

## OS-level consequences

### Windows

Windows exposes **two audio endpoints per paired headset**:
- `<Device Name> Stereo` — the A2DP sink.
- `<Device Name> Hands-Free` — the HFP endpoint (both input and output).

Windows has *three* default-device roles:
- **Playback** (default). Music, games, YouTube.
- **Communications**. The one Windows expects VoIP apps to pick up.
- **Recording**. Microphone input.

You can set Stereo as default Playback and Hands-Free as default Communications, and *well-behaved* VoIP apps will ring on Stereo and conduct the call on Hands-Free. Many apps (older versions of Viber, Teams on certain builds, Zoom in some configurations) ignore the Communications default and force their own routing, which is why in-app audio-device settings exist.

### Linux (BlueZ + PipeWire / PulseAudio)

Similar split — PipeWire shows a2dp-sink and headset-head-unit nodes for the same device. PulseAudio behaves the same way with different node names. Manual switching via `pactl set-card-profile` or `wpctl set-profile` lets you lock the device to A2DP so nothing can downgrade it; the trade-off is identical to the Windows "disable Hands-Free" approach below.

### macOS

Switches silently and relatively well. Fewer knobs to turn, fewer things to break; also fewer ways to override the OS's decision.

## The fix: LE Audio (Bluetooth 5.2+)

Bluetooth 5.2 (2020) introduced **LE Audio**, a new audio stack on the LE radio that supersedes the Classic A2DP+HFP split. Key pieces:

- **LC3 codec** (Low-Complexity Communication Codec). Low power, good quality at low bitrates. Replaces SBC *and* CVSD/mSBC with a single codec that scales from telephone quality up to music.
- **Isochronous channels**. Multiple simultaneous audio streams on one link with shared timing. This is what makes *stereo output + mic active at the same time* possible — the long-standing Classic Bluetooth limitation finally goes away.
- **Auracast**. One-to-many broadcast audio ("TV shared to many headsets", "airport PA to hearing aids"). Not relevant to private headphones.

Windows 11 23H2 added native LE Audio support with a feature Microsoft calls **"Super-Wideband Stereo"** — the headphone stays in stereo even when an app opens the mic. It only works when **all four** of these are true:
1. Windows 11 build 22631 (23H2) or newer.
2. PC has a Bluetooth 5.2+ radio that advertises LE Audio support.
3. Headset supports LE Audio with LC3.
4. The latest Bluetooth driver from the laptop vendor is installed.

**Soundcore Life Q35 does not support LE Audio**, so none of this applies to it — you're stuck with Classic A2DP/HFP. Newer Soundcore models (Space One, Space Q45 Pro) and competitors (Sony WF-1000XM5, JBL Tour One M2, Sennheiser Accentum Plus) do support LE Audio.

## Pairing-key angle (what bondsync actually syncs)

Everything above is about audio *routing*. bondsync syncs the *pairing* — the keys that let the headset trust the host at all. Two different concerns:

| Concern                         | Managed by                        | bondsync's role                        |
|---------------------------------|-----------------------------------|--------------------------------------|
| Pairing / bonding keys          | OS key store (BlueZ / registry / plist) | Primary focus — scan + sync |
| Active profile (A2DP vs HFP)    | OS audio router (at runtime)      | Not involved                         |
| Codec choice (SBC / aptX / LC3) | Both ends negotiate at connect    | Not involved                         |
| Default playback device         | OS user setting                   | Not involved                         |

After a successful sync, the headset connects without re-pairing on every OS. What happens *after* the handshake — which profile is active, which codec was picked, which app got routed where — is entirely downstream of bondsync.

## Mitigations for the mutual-exclusion trap (without new hardware)

Ranked by invasiveness:

1. **Use a different microphone for voice calls.** Laptop built-in or a USB mic. Set it as the Recording / default Communications input. HFP never activates → A2DP stays up. You lose the headset mic; for a dual-mic laptop this is often fine.
2. **Set Hands-Free as default Communications device** (Windows: Sound settings → Advanced → Communications dropdown). Helps apps that respect it; doesn't help the ones that don't.
3. **Disable the Hands-Free endpoint entirely.** Device Manager → `Hands-Free AG Audio` → Disable device. Stereo stays locked on, no mic ever on the headset. Nuclear option.
4. **Replace the headset** with an LE Audio-capable model and a Windows 11 23H2+ laptop. Long-term fix.

## Worked example: gaming + VoIP call simultaneously (Windows 10, Classic-BT headset)

Scenario: play Dota 2 through Bluetooth headphones *while* on a Viber call, without the game audio dropping to telephone quality when the call starts. Below is the exact setup; the mechanism is mitigation #1 above.

Config:

- **Windows → Settings → System → Sound → Input**: `Laptop microphone` (not the Soundcore). Do the same under *Advanced sound options → Recording* for Communications default.
- **Viber → Settings → Audio & Video → Speakers**: `Soundcore Q35 Stereo` (not `Soundcore Q35 Hands-Free`).
- **Viber → Settings → Audio & Video → Microphone**: `Laptop microphone`.
- **Dota 2**: no config needed — uses the system default output, which is Soundcore Stereo.

Why this works: nothing in the chain ever asks for the Soundcore's HFP endpoint. The headset stays in A2DP. Dota's stereo audio and Viber's call audio both flow through the same A2DP stream (Windows mixes them). The mic input comes from the laptop, so neither app triggers the profile switch.

Caveats:

- The laptop mic quality will be whatever your laptop has. If a call participant complains, upgrade to a USB mic — same chain, better capture.
- Some VoIP apps hard-code the Communications default device and ignore in-app audio settings. Viber generally respects them; Teams and Zoom are inconsistent across versions. If the game audio still drops when a call starts, the app is forcing HFP — check its "advanced audio" / "tethered device" settings for an override.
- Call participants will hear your side in Soundcore's mic position (= laptop mic position). Relative audio localization in the game is unaffected.

## Further reading

- Microsoft Q&A on preventing the HFP switch: https://learn.microsoft.com/en-us/answers/questions/4277306/how-to-prevent-switch-from-stereo-to-hands-free-pr
- Windows 11 Super-Wideband Stereo coverage: https://www.techpowerup.com/340427/windows-11-gets-support-for-super-wideband-stereo-bluetooth-le-audio
- Enabling LE Audio / LC3 on Windows 11: https://digitash.com/microsoft/windows/enable-configure-bluetooth-le-audio-windows-11/
- Bluetooth SIG — LE Audio overview: https://www.bluetooth.com/learn-about-bluetooth/recent-enhancements/le-audio/
- Why headphones sound bad while gaming (A2DP → HFP explained plainly): https://www.itechguides.com/how-to-fix-audio-quality-drop-in-bluetooth-headphones-while-gaming-on-windows-11/
