# Eve's Murmur

I made Eve's Murmur to hear my own microphone through my headphones on Windows. It lets you choose the input and output devices separately, test the output, and adjust what you hear without changing the microphone input level.

## Get started

1. Download the Windows x64 ZIP from [GitHub Releases](https://github.com/evelinasikorska/evemurmur/releases/latest), extract it, and run `eves-murmur.exe`.
2. Select your microphone and the output your headphones are connected to. Use **Test output** to play a short tone through that device.
3. Select **Start monitoring** and adjust the monitoring volume. **Mute output** silences playback while the microphone meter stays active. **Stop monitoring** releases the devices so you can switch them.

Eve's Murmur remembers your devices, volume, and mute setting. Monitoring is off each time you launch the app. The delay you hear depends on the Windows audio buffers, driver, and headphones.

## Using it with OBS

Eve's Murmur uses WASAPI shared mode, which allows OBS to use the same microphone if the driver supports it. If OBS captures the entire headphone output through **Desktop Audio** or **Audio Output Capture**, your monitored voice can go into the stream or recording. To keep it out of the mix, choose an output OBS does not capture, or use per-app audio capture and disable full-device capture. See the [OBS Application Audio Capture Guide](https://obsproject.com/kb/application-audio-capture-guide).

## Build from source

Install Rust for Windows with the MSVC toolchain and Visual Studio Build Tools with the C++ workload. Run this from the repository root:

```powershell
cargo build --release --locked
```

The executable is written to `target/release/eves-murmur.exe`.
