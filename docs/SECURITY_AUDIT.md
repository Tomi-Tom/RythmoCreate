# Audit de sécurité des composants embarqués (2026-12-15)

## Résultats

| composant | provenance | analyse statique | analyse dynamique |
|-----------|-----------|------------------|-------------------|
| yt-dlp 2026.12.12 (`yt-dlp_linux`) | ✅ signature GPG valide (clé AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581, aussi sur keyserver.ubuntu.com) + empreinte GitHub concordante | PyInstaller (Python 3.14), lanceur non-PIE ; contenu inspecté (lecteur d'archive maison) : uniquement yt_dlp, stdlib et dépendances documentées | `--version` : aucune connexion (seul test IPv6 sur ::1) |
| ffmpeg / ffprobe 7.0.2 (johnvansickle) | ⚠️ pas de signature ; MD5 du même serveur, mais identique dans les archives web.archive.org de juillet et novembre 2026 | statique, **non-PIE, RELRO partiel** ; **version d'août 2024 (non mise à jour)** | aucune connexion réseau sur nos usages |
| appimagetool (continuous) | build GitHub Actions officiel, empreinte GitHub ; pas d'attestation | static-pie, durci | **télécharge le runtime type2 sur GitHub pendant la construction** ; ne lance que ses outils internes ; n'écrit rien hors du dossier de travail |
| runtime type2 (intégré à l'AppImage) | ✅ signature GPG valide (clé 570C 77AC EA40 C0F1 B758 902C BF96 CCA5 6490 F695, dans le dépôt depuis mai 2024) | identique octet par octet au fichier officiel, hors les 16 octets `.digest_md5` remplis par appimagetool | — |
| rythmo / rythmo-app | notre compilation | PIE, RELRO complet, pile non exécutable ; domaines : huggingface.co, github.com (modèles) | **analyse complète sans aucune connexion** quand les modèles sont présents |
| AppImage finale | — | exactement 12 fichiers, identiques octet par octet à l'AppDir et aux binaires vérifiés | — |

## Durcissements appliqués

- ffmpeg/ffprobe : `-protocol_whitelist file,pipe` avant chaque entrée (constante `media::SAFE_INPUT`) :
  un média piégé ne peut plus faire contacter un serveur.
- yt-dlp : `--ignore-config --no-plugin-dirs --no-remote-components --no-cookies-from-browser --no-exec`
  et `--ffmpeg-location` vers le ffmpeg vérifié.
- Script AppImage : empreintes vérifiées (MD5 / SHA-256), arrêt et suppression si elles diffèrent.

## Reste à faire

1. Remplacer le ffmpeg 7.0.2 par une version à jour construite de façon transparente (BtbN FFmpeg-Builds,
   GitHub Actions, `checksums.sha256`) ; vérifier ses protections (PIE).
2. Fournir le runtime à appimagetool (`--runtime-file`) après vérification GPG, pour supprimer le
   téléchargement non vérifié pendant la construction.
3. `cargo audit` sur nos dépendances Rust (vulnérabilités connues).
4. Reconstruire l'AppImage et refaire les contrôles (empreintes, contenu, ffmpeg embarqué utilisé).
