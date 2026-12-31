// L'eau. À essayer pendant que vous jouez : changez une formule, puis « Compiler et charger ».
// Rien n'est compilé par l'atelier : le processeur graphique lit ce texte.
//
// Lu deux fois : POINTS place les points, l'autre colore les pixels. Reflow donne à l'un point,
// normale, coord et teinte ; aux deux camera, place, couleur, nombres et image. L'autre écrit
// pixel. VARIE passe une valeur du premier au second.
VARIE vec2 lieu;

#ifdef POINTS
void main() {
  vec4 p = place * vec4(point, 1.0);
  lieu = p.xz;
  gl_Position = camera * p;
}
#else
void main() {
  float t = nombres.x;
  float v = sin(lieu.x * 1.7 + t) + sin(lieu.y * 2.3 - t * 1.3) + sin((lieu.x + lieu.y) * 1.1 + t * 0.7);
  pixel = vec4(couleur.rgb * (1.0 + 0.10 * v) + 0.25 * smoothstep(2.2, 3.0, v), couleur.a);
}
#endif
