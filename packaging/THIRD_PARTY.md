# Composants tiers

RythmoCreate est distribué sous licence MIT. Il intègre ou télécharge les composants suivants.

## Embarqués dans les paquets

| composant | licence | rôle |
|-----------|---------|------|
| FFmpeg 9.1 (build BtbN, GPL) | GPL v3 (voir ffmpeg-LICENSE.txt) — sources : https://ffmpeg.org, recette : https://github.com/BtbN/FFmpeg-Builds | décodage, encodage vidéo/audio |
| yt-dlp | Unlicense — https://github.com/yt-dlp/yt-dlp | ouverture d'adresses web (optionnel) |
| whisper.cpp | MIT | transcription |
| ONNX Runtime | MIT | exécution des modèles ONNX |
| Runtime AppImage type2 | MIT | démarrage de l'AppImage (signature GPG vérifiée) |
| IBM Plex Sans / Mono | SIL Open Font License 1.1 | police de l'interface et de la bande |
| Lilita One | SIL Open Font License 1.1 | police « arrondie » de la bande |
| egui / eframe, tiny-skia, rodio… | MIT / Apache-2.0 | interface, rendu, audio |

## Modèles téléchargés au premier usage (puis hors ligne)

| modèle | licence | source |
|--------|---------|--------|
| Whisper (ggml, whisper.cpp) | MIT | huggingface.co/ggerganov/whisper.cpp |
| Silero VAD | MIT | huggingface.co/ggml-org/whisper-vad |
| wav2vec2 XLSR-53 français | Apache-2.0 | jonatasgrosman/wav2vec2-large-xlsr-53-french (export ONNX XDcobra) |
| wav2vec2 Base 960h | Apache-2.0 | facebook/wav2vec2-base-960h (export onnx-community) |
| WeSpeaker ResNet34-LM | Apache-2.0 | wespeaker (via sherpa-onnx) |
| UVR MDX-Net Voc FT | MIT | Ultimate Vocal Remover (via sherpa-onnx) |

L'utilisateur reste responsable du respect des droits des contenus qu'il traite ou télécharge.
