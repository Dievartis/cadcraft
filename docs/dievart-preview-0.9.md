# CADCraft – Dievartis Preview 0.9

Version Windows x64 du fork Dievartis, basée sur CADCraft 0.21.0. Le numéro de fork apparaît dans **Aide → À propos**.

- **Hachures personnalisées.** La capture par deux coins reprend les segments du dessin et les polylignes ouvertes ou fermées à segments droits. Un cadre quadrangulaire correspondant à la tuile sert au raccord du motif et est exclu des traits imprimés. Le motif pierre a été validé sur Windows par Dievartis. Les sommets des polylignes capturées sont arrondis sur une grille de 2 048 subdivisions par côté pour conserver les raccords au format PAT.
- **Impression.** Les couleurs vraies RVB présentes dans le dessin apparaissent dans la liste des styles de PlotterManager. Chaque couleur peut recevoir ses propres paramètres d’impression, appliqués à l’aperçu et aux exports PDF et SVG.
- **Isolation.** Le type de ligne SOFT_INSULATION_100 reprend le profil à boucles arrondies sans croisement. Dans un dessin en millimètres, une échelle de 1,4 donne une épaisseur de 140 mm.
- **Blocs, groupes et palette.** Répétition linéaire paramétrable par quantité et espacement dans l’éditeur de blocs. La copie d’un groupe conserve un groupe indépendant après réouverture du DXF. Le noir occupe la dixième case de la palette.

Merci à l’équipe ArtCraft, aux contributeurs de CADCraft et à freemans32 pour les bibliothèques métier intégrées au fork. Merci également à Tangpixel2296, aldozar, florumpl, MarekSpodBiedry, Alex-BB44, ATARYS-LAB, barmaninbox, wovadi, nicholasgower, midasmatterhorn et mattlafy pour les contributions communautaires reprises au fil des versions. [Contributions et PR d’origine](https://github.com/Dievartis/cadcraft/blob/bc1bf538012eeb34bb44e06f8fb61259bdc30729/docs/dievart-preview-0.7.md)

Pour utiliser la version portable, extraire le ZIP Win64 puis lancer `cadcraft.exe`. La somme SHA-256 est fournie avec l’archive.
