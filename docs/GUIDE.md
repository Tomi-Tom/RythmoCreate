# Guide d'utilisation

## 1. Ouvrir une vidéo

- **Fichier › Ouvrir une vidéo…**, glisser-déposer un fichier dans la fenêtre, ou **Ouvrir une adresse web…**
  (YouTube et autres sites, via yt-dlp).
- Un projet (`.rythmo.json`) mémorise le média, les dialogues, les locuteurs et le style.
- Les modifications non enregistrées sont sauvegardées toutes les minutes : en cas de fermeture brutale,
  l'écran d'accueil propose de les **restaurer**.

## 2. Obtenir les dialogues

**Analyser les dialogues…** (en haut à droite) :

| option | effet |
|--------|-------|
| Piste audio | choisir la VF ou la VO d'un fichier multipiste |
| Langue | français, anglais, ou détection automatique |
| Modèle | Large v3 Turbo (meilleur, GPU conseillé) → Base (rapide) |
| Plage | film entier ou plage sélectionnée (I / O, ou Maj + glisser la règle) |
| Locuteurs | identification automatique ; nombre imposé si vous le connaissez |
| Isoler les voix | retire musique et bruitages avant la transcription (films ; lent sans GPU) |

Autre possibilité : **Fichier › Importer des sous-titres…** (.srt / .vtt) — le texte est repris tel quel puis
recalé mot par mot sur la voix. Idéal si vous avez déjà le texte exact (adaptation VF par exemple).

Les modèles sont téléchargés **une seule fois** (Outils › Modèles d'IA… pour les préparer à l'avance),
ensuite tout fonctionne hors ligne.

## 3. Corriger (espace Édition)

- Cliquer un mot dans la timeline ; **double-clic** pour modifier son texte.
- **Glisser** un mot pour le déplacer, **glisser un bord** pour l'étirer.
- Texte de toute la réplique : champ « Réplique » (validé en quittant le champ) puis **Recaler**.
- **1 – 9** : attribuer la réplique au locuteur n ; renommer / recolorer les locuteurs dans le panneau.
- **Outils** : recaler tous les mots, recaler la plage, réidentifier les locuteurs.

## 4. Régler le style (espace Style)

À l'arrêt, l'aperçu tourne en boucle (dialogues du projet ou texte d'exemple) : chaque réglage est visible
immédiatement. Préréglages, vitesse de défilement, position de la barre de synchro, hauteur, nombre de lignes,
police (droite / arrondie), couleurs, contour, repères (décompte, noms, plans, animation du mot).

## 5. Exporter (espace Export)

- **Vidéo avec bande incrustée** (MP4) et/ou **bande seule avec transparence** (MOV ProRes 4444) en une passe.
- Film entier ou plage sélectionnée (pratique pour valider un extrait avant le film complet).
- **Fichier › Exporter les sous-titres** : SRT ou WebVTT, avec ou sans noms des locuteurs.

## Raccourcis

| touche | action |
|--------|--------|
| Espace | lecture / pause |
| ← → | image précédente / suivante (Maj : une seconde) |
| I / O | début / fin de plage à la tête de lecture |
| Tab / Maj+Tab | mot suivant / précédent |
| Alt + ← → | décaler le mot d'une image (Maj : 10 images) |
| N | ajouter un mot à la tête de lecture |
| Suppr | supprimer le mot |
| 1 – 9 | attribuer la réplique au locuteur |
| Ctrl + molette | zoom de la timeline |
| Ctrl+Z / Ctrl+Y | annuler / rétablir |
| Ctrl+S | enregistrer |

## Ligne de commande

`rythmo --help` : `analyze`, `speakers`, `realign`, `import-subs`, `export-subs`, `export`, `models`, `info`…
