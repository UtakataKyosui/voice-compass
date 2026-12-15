[package]
name = "voice_compass"
edition = "v0.13.3"
version = "0.1.0"

[dependencies]
ael = { path = ".gen/ael" }
packs = { path = ".gen/packs" }

[ael]
ignore = ["src/vite-env.d.ts", "vite.config.ts", ".agents/**", ".claude/**"]
