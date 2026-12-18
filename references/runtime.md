# Runtime setup and recovery

解压后，将包含 `SKILL.md` 的完整目录命名为 `solid-background-extractor`。Windows 默认安装目录为 Codex 的 `%USERPROFILE%\.codex\skills\` 或 WorkBuddy 的 `%USERPROFILE%\.workbuddy\skills\`。在新对话中手动调用。

Normal Windows entry points are offline: `scripts/launch.ps1 ensure` selects a compatible environment; `exec` runs a helper with it. The bundled MobileSAM source and weights need no Git or separate download. WorkBuddy can use this skill on a machine without Codex.

- **First setup.** If no compatible runtime exists, the coordinator runs `scripts/launch.ps1 init` once. On Windows x64 it can provision portable Python 3.12 under `.runtime/python312` and matching binary wheels under `.runtime/cpu-py312`. Python and packages come from Tsinghua mirrors. Report unavailable wheels or mirror errors; do not change mirrors or compile packages per image.
- **Reuse.** A `cpu-pyXY` directory contains packages for the corresponding interpreter. A change in the host's default Python does not require reinstalling Torch. For batch work pass the validated interpreter and execution environment returned by `ensure` to all workers. Keep the runtime and shared pip cache outside image cleanup.
- **Moved installation or failed discovery.** Re-run `ensure` at the new location. To register an existing matching interpreter, run `python -B scripts/bootstrap.py register --python <matching-python.exe> --path <shared-dependency-directory>`; registration checks imports. Preserve an incompatible or partial installation for diagnosis. Check the lock owner before touching an installation lock.
- **Distributing the skill.** Include the bundled model, provenance, licenses and scripts. Exclude local environments, runtime records, locks and caches. For a portable-installation audit, `SBE_PORTABLE_ONLY=1` disables discovery of external interpreters.
