# À faire sur le PC Windows (RTX 5070)

Note pour la session de dev sur le PC Windows + RTX 5070 : tout ce qui n'a pas pu être
installé ou testé sur le portable Linux (GPU Intel uniquement). À dérouler dans l'ordre,
cocher au fur et à mesure, puis commit + push.

## 1. Outils à installer

- [ ] **Git** + **GitHub CLI** (`winget install Git.Git GitHub.cli`), puis `gh auth login` et cloner `Tomi-Tom/RythmoCreate`.
- [ ] **Visual Studio 2022 Build Tools** avec la charge « Développement Desktop en C++ » (compilateur MSVC, SDK Windows).
      Nécessaire pour Rust (cible `x86_64-pc-windows-msvc`), whisper.cpp et CUDA (nvcc s'appuie sur MSVC).
- [ ] **Rust** via `rustup` (stable, cible MSVC). Version utilisée sur Linux : 1.100.
- [ ] **CMake** (`winget install Kitware.CMake`) : compile whisper.cpp.
- [ ] **LLVM/Clang** (`winget install LLVM.LLVM`) : `bindgen` de whisper-rs a besoin de `libclang`.
      Si erreur « Unable to find libclang » : `setx LIBCLANG_PATH "C:\Program Files\LLVM\bin"`.
- [ ] **CUDA Toolkit ≥ 12.8** : les RTX 50xx (Blackwell, sm_120) ne sont pas supportées avant.
      Vérifier `nvcc --version` et que `CUDA_PATH` est défini. Pilote NVIDIA à jour.
- [ ] **cuDNN 9** (pour CUDA 12) : requis par le CUDA Execution Provider d'onnxruntime (alignement).
      Ajouter son dossier `bin` au `PATH`.
- [ ] **ffmpeg** (`winget install Gyan.FFmpeg`) : vérifier `ffmpeg -encoders | findstr nvenc` → `h264_nvenc`.

## 2. Compilation et tests

> La CI GitHub (`.github/workflows/ci.yml`) compile et teste déjà le projet sous **Windows (CPU)** à chaque
> envoi : la base MSVC est validée. Reste à vérifier sur la machine : CUDA, le GPU et l'interface.

- [ ] `cargo build --release` (CPU d'abord, pour isoler les problèmes MSVC/clang).
- [ ] `cargo test` → tout doit passer (dont la détection de plans, qui utilise ffmpeg).
- [ ] `cargo build --release --features cuda` (whisper.cpp CUDA + onnxruntime GPU).
      Si la compilation CUDA de whisper.cpp ne vise pas sm_120 : essayer `set CMAKE_CUDA_ARCHITECTURES=120`
      (ou `native`).
- [ ] Vérifier **au runtime** que le GPU est vraiment utilisé :
  - log whisper.cpp : il doit mentionner le backend CUDA et la RTX 5070 ;
  - onnxruntime : vérifier que le CUDA EP est bien enregistré (sinon il retombe silencieusement sur le CPU) ;
  - `nvidia-smi` pendant une transcription.
- [ ] Si besoin, la feature `vulkan` est une alternative GPU (sans CUDA Toolkit).

## 3. Ajustements GPU à faire dans le code

- [ ] **Alignement** : le modèle FR actuel est en **int8** (quantification dynamique, idéal CPU mais
      mal supporté par le CUDA EP). Sur GPU, utiliser `onnx/model_fp16.onnx` ou `model.onnx` (fp32) du même
      dépôt (révision `3c0b587393628693a0188aef25d29d6212dc8130`) : choisir automatiquement selon `use_gpu`
      dans `crates/rythmo-engine/src/align.rs` (`model_for`).
- [ ] **Whisper** : vérifier que `large-v3-turbo` (q5_0) est bien le meilleur compromis sur la 5070 ; tester
      la version non quantifiée `ggml-large-v3-turbo.bin` (meilleure qualité, la VRAM le permet).
- [ ] **Export** : vérifier que `Encoder::Auto` choisit bien NVENC et mesurer les images/s.
      Si le rendu de la bande (CPU, tiny-skia) devient le goulot, envisager un rendu GPU (wgpu).

- [ ] **Isolation des voix** : vérifier que le CUDA EP accélère bien UVR-MDX-NET (CPU portable : ~0,55× temps réel) ;
      mesurer la vitesse sur un film complet et l'activer par défaut si le GPU est détecté.
- [ ] **Locuteurs** : tester sur un vrai film (beaucoup de personnages, voix proches, répliques courtes) et
      ajuster `DEFAULT_THRESHOLD` dans `crates/rythmo-engine/src/speakers.rs` si besoin.

## 4. Validation sur un vrai film

- [ ] Transcrire + aligner **un film complet** en VF : mesurer le temps total, la VRAM, la RAM
      (l'audio entier d'un film de 2 h ≈ 460 Mo en f32 : envisager un traitement en flux si gênant).
- [ ] Tester un MKV **multi-pistes** (VF + VO) : `--audio-track`, et `ffprobe` liste bien les langues.
- [ ] Tester la VO anglaise (`--lang en`).
- [ ] Exporter le film complet (vidéo incrustée + bande ProRes alpha) et vérifier la synchro à la fin
      du film (dérive éventuelle si fps variable / 23.976).
- [ ] Chemins Windows avec espaces et accents (`C:\Users\...\Vidéos\Mon film.mkv`).

## 5. Packaging Windows

- [ ] S'inspirer de `packaging/linux/build-appimage.sh` (même logique : binaires + outils embarqués).
- [ ] Outils embarqués à côté de `rythmo-app.exe` (ou dans `tools\`) : ils sont trouvés automatiquement
      (`media::tool`) — `ffmpeg.exe`/`ffprobe.exe` (build gyan.dev « essentials ») et `yt-dlp.exe`.
- [ ] Icône de l'exécutable : `assets/icon.png` → `.ico` (crate `winres` ou `embed-resource`).
- [ ] Mentions de licences : `packaging/THIRD_PARTY.md` + licence GPL de ffmpeg.

- [ ] Installeur (ex. `cargo-wix` / Inno Setup) incluant : `ffmpeg.exe`/`ffprobe.exe` (via `RYTHMO_FFMPEG`),
      les DLL onnxruntime (copiées par `ort` à côté de l'exe), et les DLL CUDA/cuDNN nécessaires
      (ou détection + message clair si absentes, avec repli CPU).
- [ ] Les modèles restent téléchargés au premier lancement dans `%LOCALAPPDATA%\RythmoCreate\models`.
- [ ] Vérifier qu'aucun compte / clé n'est requis nulle part.
