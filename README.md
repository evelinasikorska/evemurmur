# Eve's Murmur

A lightweight Windows app for hearing your own microphone in your headphones (voice monitoring). Select your microphone and headphones, then click **Start monitoring**. The slider adjusts the monitoring volume. Use **Mute output** to silence playback while keeping the microphone level meter active. Click **Stop monitoring** to change devices or release the microphone.

The app remembers your devices, volume, and mute setting when you close it. Monitoring starts off each time you open the app. Choose the output your headphones are physically connected to. Use **Test output** to play a short tone through that device before turning on the microphone.

## Using it with OBS

Eve's Murmur uses WASAPI shared mode, so OBS can access the microphone at the same time if the driver supports it. If OBS captures your entire headphone output through **Desktop Audio** or **Audio Output Capture**, your monitored voice can be included in the stream or recording. For private monitoring, choose a headphone output OBS does not capture, or capture the apps you want individually and disable full-device capture. [OBS Application Audio Capture Guide](https://obsproject.com/kb/application-audio-capture-guide).

Latency depends on Windows audio buffers, the driver, and the headphones.

## Building from source

Install Rust for Windows and the MSVC Build Tools. From the repository root, run the following command.

```powershell
cargo build --release --locked
```

The executable is written to `target/release/eves-murmur.exe`.
