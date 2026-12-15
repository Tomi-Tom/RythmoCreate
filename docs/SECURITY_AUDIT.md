# Audit de sécurité des composants embarqués (2026-12-15)

## Résultats

| composant | provenance | analyse statique | analyse dynamique |
|-----------|-----------|------------------|-------------------|
| yt-dlp 2026.12.12 (`yt-dlp_linux`) | ✅ signature GPG valide (clé AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581, aussi sur keyserver.ubuntu.com) + empreinte GitHub concordante | PyInstaller (Python 3.14), lanceur non-PIE ; contenu inspecté (lecteur d'archive maison) : uniquement yt_dlp, stdlib et dépendances documentées | `--version` : aucune connexion (seul test IPv6 sur ::1) |
| ~~ffmpeg 7.0.2 (johnvansickle)~~ — **remplacé** | pas de signature ; MD5 du même serveur (stable dans web.archive.org) | statique, non-PIE, RELRO partiel ; version d'août 2024 | aucune connexion |
| **ffmpeg / ffprobe 9.1 (BtbN, 2026-12-15)** | ✅ empreinte du fichier `checksums.sha256` = empreinte GitHub ; construit par GitHub Actions | **PIE, RELRO complet**, pile non exécutable ; dépend uniquement de la glibc (≥ 2.28) | analyse + export complets : **aucune connexion** |
| appimagetool (continuous) | build GitHub Actions officiel, empreinte GitHub ; pas d'attestation | static-pie, durci | avec `--runtime-file` : **aucune connexion** ; ne lance que ses outils internes ; n'écrit rien hors du dossier de travail |
| runtime type2 (intégré à l'AppImage) | ✅ signature GPG valide (clé 570C 77AC EA40 C0F1 B758 902C BF96 CCA5 6490 F695, dans le dépôt depuis mai 2024) | identique octet par octet au fichier officiel, hors les 16 octets `.digest_md5` remplis par appimagetool | — |
| rythmo / rythmo-app | notre compilation | PIE, RELRO complet, pile non exécutable ; domaines : huggingface.co, github.com (modèles) | **analyse complète sans aucune connexion** quand les modèles sont présents |
| AppImage finale | — | contenu identique octet par octet à l'AppDir et aux binaires vérifiés ; runtime = runtime signé hors `.digest_md5` | — |
| construction complète | — | — | connexions uniquement vers les plages GitHub publiées (`api`, `web`) et le DNS local |

## Durcissements appliqués

- ffmpeg/ffprobe : `-protocol_whitelist file,pipe` avant chaque entrée (constante `media::SAFE_INPUT`) :
  un média piégé ne peut plus faire contacter un serveur. Passage à ffmpeg 9.1 (à jour, PIE).
- yt-dlp : `--ignore-config --no-plugin-dirs --no-remote-components --no-cookies-from-browser --no-exec`
  et `--ffmpeg-location` vers le ffmpeg vérifié.
- Script AppImage :
  - ffmpeg : deux sources d'empreinte concordantes exigées ;
  - yt-dlp et runtime : **signatures GPG** vérifiées contre des empreintes de clés inscrites dans le script,
    dans un trousseau isolé ;
  - runtime fourni à appimagetool (`--runtime-file`) : plus aucun téléchargement non vérifié ;
  - arrêt et suppression du fichier à la moindre discordance.

## Reste à faire

1. ~~ffmpeg à jour~~ ✅  2. ~~runtime vérifié et fourni~~ ✅  4. ~~reconstruction et contrôles~~ ✅
3. `cargo audit` sur nos dépendances Rust (vulnérabilités connues).
