# RythmoCreate — Design

Logiciel de bureau **Windows / Linux**, **gratuit, 100 % local, sans compte ni crédits**,
qui génère des **bandes rythmo** pour des films complets (doublage amateur, qualité soignée).

## Objectifs

1. Extraire **tous les dialogues** d'un film (VF d'abord, VO ensuite) par reconnaissance vocale locale.
2. Caler **chaque mot** (début + durée) sur l'audio, le plus précisément possible.
3. Éditer / corriger (texte, timing, personnages) dans une timeline.
4. Prévisualiser un extrait en temps réel avec les options (vitesse de défilement, style…).
5. Exporter le film complet : **vidéo avec bande incrustée** et **bande seule (alpha)** en une passe.

Non-objectifs (v1) : adaptation/traduction automatique VO→VF, collaboration en ligne.

## Pipeline d'analyse

```
film.mkv ──ffmpeg──▶ audio 16 kHz mono (piste choisie : VF ou VO)
   │
   ├─▶ VAD (Silero, ONNX)          → zones de parole (évite les hallucinations dans les silences)
   ├─▶ [option] isolation des voix (UVR MDX-Net Voc_FT, ONNX, STFT/iSTFT en Rust, en flux)
   │      → voix isolée de la musique / bruitages (mesuré : SI-SDR −9,8 → +13,7 dB ;
   │        écart de transcription 44 % → 12 % sur voix + musique)
   ├─▶ ASR Whisper (whisper.cpp via whisper-rs, CUDA si dispo) → segments + mots (timestamps DTW)
   ├─▶ Alignement forcé CTC (wav2vec2 ONNX, Viterbi en Rust) → bornes par mot ~20-50 ms
   └─▶ Locuteurs : empreinte vocale par réplique (WeSpeaker ResNet34, fbank Kaldi en Rust)
       + regroupement hiérarchique (lien moyen, cosinus) → « Locuteur 1, 2… » renommables
                                   ▼
                         projet .rythmo (JSON)
```

- Modèles téléchargés **une seule fois** depuis Hugging Face (public, sans compte) dans le cache local, puis hors ligne.
- GPU : build `--features cuda` (RTX 5070 / Blackwell → CUDA ≥ 12.8). CPU sinon.
- Entrée alternative : importer un `.srt` existant → texte fiable, seul l'alignement est calculé.

## Modèle de données (`rythmo-core`)

```
Project { media, audio_track, language, fps, speakers[], lines[], cuts[], style }
Line    { id, speaker_id, words[] }
Word    { text, start, end }            // secondes (f64)
Cut     { time }                        // changements de plan (détection ffmpeg scdet)
```

Toute la timeline est en secondes ; le rendu est **une fonction pure `render(project, style, t) -> image`**,
ce qui garantit aperçu == export.

## Rendu de la bande (`rythmo-render`)

- `tiny-skia` (raster CPU) + `ab_glyph` (police).
- La bande défile de droite à gauche à `pixels_per_second` (option « vitesse »).
- Le texte de chaque mot est **étiré horizontalement** pour occuper exactement sa durée → le mot passe sous la
  barre de synchro pile au moment où il est prononcé.
- Style « dynamique / fun » : une piste colorée par personnage, mots en pastilles arrondies, barre de synchro
  lumineuse, mot courant qui « pulse », repères de changements de plan, compte à rebours avant une réplique.

## Export

- Une seule passe de rendu des images de bande (RGBA) envoyées à ffmpeg :
  - **incrustée** : `overlay` sur la vidéo source → H.264 (NVENC si dispo, sinon x264), audio copié ;
  - **bande seule** : ProRes 4444 avec alpha (`.mov`) pour un logiciel de montage.
- Les deux sorties partagent le rendu → coût supplémentaire faible (encodage seulement).

## Architecture (workspace Cargo)

Dépendances à sens unique : `core` ← `render` ← `engine` ← `cli` / `app`.

```
rythmo-core      modèle de données pur (aucune E/S lourde)
  model            Speaker, Line, Word
  style            Rgba, Style, Layout, BandFont, Preset (+ PRESETS)
  project          Project, format JSON versionné (FORMAT_VERSION), sauvegarde atomique
  edit             opérations d'édition testables (ajout, suppression, scission, fusion, décalage…)
  formats/         sous-titres SRT / WebVTT (import & export)

rythmo-render    rendu de la bande : render(project, t) -> image (aperçu == export)

rythmo-engine    calcul
  task             Task : progression + annulation (erreur typée Cancelled)
  models           catalogue ModelSpec (id, url figée, taille, licence, usage), cache, sessions ONNX
  media/           ffprobe, AudioSource (extraction), cuts (plans), sources (fichier / URL via yt-dlp)
  stages/          traits Transcriber, WordAligner, SpeakerIdentifier, VoiceIsolator
                   + implémentations Whisper, CTC wav2vec2, WeSpeaker, UVR MDX-Net
  pipeline         analyze / identify_speakers / realign : assemblage des étapes
  export           rendu des images + ffmpeg (incrustée + bande alpha en une passe)

rythmo-cli       commandes : info, analyze, speakers, realign, import-subs, export-subs, models, export…
rythmo-app       interface egui
  app/             état + un module par zone (topbar, stage, inspector/, transport, dialogs…)
  jobs             tâches de fond génériques Job<K> (n'importe quelle opération du moteur)
  history          annulation par instantanés
  settings         préférences + projets récents + copie de secours
  player           lecture vidéo/audio synchronisée
  timeline         timeline éditable
  theme, preview, waveform
```

**Étendre** :
- un nouveau moteur de transcription / séparation → implémenter le trait de `stages/` ;
- un nouveau modèle → une entrée `ModelSpec` dans `models` (téléchargement et écran « Modèles » génériques) ;
- un nouveau format de sous-titres → un module dans `core/formats` + une variante de `SubtitleFormat` ;
- une nouvelle opération longue dans l'interface → `Job::spawn(titre, JobKind::…, |task| …)`.

ffmpeg est appelé en sous-processus (binaire fourni avec l'installeur Windows).

## Jalons

1. **M1** — core + rendu + CLI : à partir d'un JSON de mots, produire un extrait vidéo avec bande. ✅
2. **M2** — ASR Whisper + VAD → projet JSON à partir d'un film. ✅
3. **M3** — alignement forcé CTC (précision mot) + détection des plans. ✅
4. **M4** — application egui : lecture, timeline éditable, options, aperçu. ✅ (première version)
5. **M5** — identification des locuteurs ✅ (test 3 voix alternées : 17/17 répliques bien attribuées, nombre de voix
   estimé correctement ; voix unique → 1 locuteur). Isolation des voix ✅, piste sans voix (M&E) ✅. Reste : packaging Windows.

## Long terme

- **N'importe quelle source** : tout fichier lisible par ffmpeg, et coller une URL (YouTube, etc.) →
  téléchargement via `yt-dlp` (outil libre, optionnel, appelé en sous-processus) → rythmo automatique.
  L'utilisateur reste responsable du respect des droits / conditions du site.
- Traduction/adaptation assistée VO → VF (modèle local), en gardant le calage sur les lèvres.
- Plus de langues d'alignement (modèles wav2vec2 par langue).

## Modèles utilisés

| rôle            | modèle                                             | licence    |
|-----------------|----------------------------------------------------|------------|
| ASR             | Whisper (ggml, whisper.cpp) — base → large-v3-turbo | MIT        |
| VAD             | Silero VAD v5.1.2 (ggml)                           | MIT        |
| Alignement FR   | jonatasgrosman/wav2vec2-large-xlsr-53-french (ONNX int8) | Apache-2.0 |
| Alignement EN   | facebook/wav2vec2-base-960h (ONNX int8)            | Apache-2.0 |
| Isolation voix  | UVR-MDX-NET-Voc_FT (ONNX, via sherpa-onnx)          | MIT (UVR)  |
| Locuteurs       | WeSpeaker ResNet34-LM VoxCeleb (ONNX, via sherpa-onnx) | Apache-2.0 (code) / VoxCeleb |
