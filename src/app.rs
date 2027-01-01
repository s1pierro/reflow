//! L'application : l'espace de travail (les fenêtres), les panneaux latéraux et, en bas
//! de l'écran, la barre de l'application avec le menu démarrer, l'heure et la batterie.
//!
//! Pour ajouter un panneau : une entrée dans `Panneau` et dans `PANNEAUX` (son côté,
//! son icône), puis son contenu dans `App::contenu_panneau`. Le menu démarrer lui donne sa
//! place, la coque (`shell`) l'ouvre, le referme et partage l'écran.

use crate::atelier::{Atelier, Lieux};
use crate::fenetres::{Cle, Fenetres, Vue};
use crate::noyau::{Noyau, VueModule, INCHANGE};
use crate::contrat::APPLET;
use crate::clavier::{self, Clavier, Disposition, Edition};
use crate::draw::{Color, Rect};
use crate::gestes::ReglagesGestes;
use crate::math::Mat4;
use crate::mesure;
use crate::mixage;
use crate::reglages::Reglages;
use crate::shell::{Layout, Shell, Side};
use crate::son;
use crate::ui::{id, sub_id, Id};
use crate::widgets::{Body, Cx, Entete, Icon, Scrolls, Theme, ACCENTS};
use std::path::PathBuf;

/// Les panneaux de l'application.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panneau {
    /// L'atelier : compiler les modules et les charger.
    Modules,
    /// Les réglages de l'interface : apparence, clavier, fichiers.
    Interface,
}

/// Les commandes du pilote propres à l'application (voir `App::piloter`).
pub const COMMANDES: &str = "panneau <nom> [oui|non], compiler, modules, fenetres [full|free], ouvrir <module>, relancer <module> [numéro], fermer <module> [numéro], revenir <module>, applet <module> [numéro], plein <module> [numéro], mesure [oui|non|tout|fenetre], son [table | <voie> <volume>|muet|sonore], manette [essai <boutons et axes>|retirer], retour, decharger";

/// Chaque panneau : son côté, son icône et son titre dans le menu démarrer.
pub const PANNEAUX: [(Panneau, Side, Icon, &str); 2] = [(Panneau::Modules, Side::Start, Icon::Pixels, "Modules"), (Panneau::Interface, Side::End, Icon::Sliders, "Préférences")];

const BARRE: Id = id("barre-application");
const PASTILLES: Id = id("pastilles");
const ESSAI: Id = id("essai-clavier");
const APPLETS: Id = id("applets");
const VOLET: Id = id("volet");

/// Une vue 3D : son rectangle à l'écran et sa matrice.
#[derive(Clone, Copy)]
pub struct Vue3d {
    pub rect: Rect,
    pub mvp: Mat4,
}

/// Ce que le moteur de rendu doit dessiner sous l'interface.
#[derive(Clone)]
pub struct Scene {
    pub workspace: Rect,
    pub vues: Vec<Vue3d>,
    /// Le fond de l'écran, que la 3D laisse voir.
    pub fond: Color,
    pub color: [f32; 3],
    pub tint: f32,
}

pub struct App {
    pub shell: Shell,
    /// Le panneau montré de chaque côté : [début, fin]. Il reste affiché pendant que
    /// son côté se referme.
    contenus: [Option<Panneau>; 2],
    /// L'apparence de l'interface.
    pub theme: Theme,
    /// Le clavier virtuel, et le champ d'essai du panneau Préférences.
    pub clavier: Clavier,
    essai: Edition,
    pub gestes: ReglagesGestes,
    onglet_interface: usize,
    /// Les crédits, à la place de l'onglet quand ils sont ouverts.
    credits: crate::credits::Credits,
    /// L'accès à tous les fichiers est accordé, et la racine du stockage partagé.
    pub acces: bool,
    pub racine: Option<PathBuf>,
    /// Où les réglages sont enregistrés, et leur dossier (celui du pilote aussi).
    pub fichier_reglages: Option<String>,
    pub dossier: Option<PathBuf>,
    /// Le dossier privé de l'application, et l'atelier qui y compile les modules.
    pub interne: Option<PathBuf>,
    /// Le dossier dont les icônes et les descriptifs sont lus.
    lu: Option<PathBuf>,
    pub atelier: Atelier,
    /// Les modules chargés et leurs exemplaires.
    pub noyau: Noyau,
    pub fenetres: Fenetres,
    /// Depuis combien de secondes les états n'ont pas été relevés.
    releve: f32,
    /// Combien d'images restent à relever après le dernier toucher.
    suites: u8,
    /// Une version précédente attend que l'atelier soit libre pour la livrer.
    a_livrer: bool,
    /// Dans le panneau Modules : le module déplié, ceux qui ont un problème mais qu'on a repliés,
    /// et la rubrique Atelier.
    deplie: Option<String>,
    replies: Vec<String>,
    atelier_ouvert: bool,
    /// Le côté du dernier panneau ouvert : Retour le referme en premier.
    dernier: Side,
    /// La table de mixage est ouverte, dans un volet elle aussi ; un seul s'ouvre à la fois.
    mixage: bool,
    table: mixage::Table,
    /// Le menu démarrer, ouvert ou non.
    demarrer: crate::demarrer::Demarrer,
    /// L'applet dont le volet est ouvert, où il est dans la barre, et la hauteur de ce qu'il montre.
    volet: Option<Cle>,
    ancre: Rect,
    hauteur_volet: f32,
    /// Les applets de la dernière image, pour le pilote.
    applets: Vec<(Cle, String, Rect)>,
    /// Ce qu'on peut toucher du menu ou de la question d'un module, s'il y en a d'ouvert ; et si
    /// Retour vient de le refermer.
    dessus: Vec<(String, Rect)>,
    replier: bool,
    /// Une sélection de texte se voit ; Retour vient de la défaire.
    selection: bool,
    deselectionner: bool,
    /// Retour n'avait plus rien à refermer : passer à l'arrière-plan.
    pub arriere_plan: bool,
    /// Le pilotage garde son armement d'un lancement à l'autre ; il était armé.
    pub pilote_memorise: bool,
    pub pilote_arme: bool,
    /// L'heure (heures, minutes) et la batterie (niveau, en charge), données par le
    /// système ; rien hors d'Android.
    pub heure: Option<(u8, u8)>,
    pub batterie: Option<(u8, bool)>,
    scrolls: Scrolls,
}

fn cote(s: Side) -> usize {
    if s == Side::Start {
        0
    } else {
        1
    }
}

impl App {
    pub fn new(dp: f32) -> App {
        App {
            shell: Shell::new(dp),
            contenus: [None; 2],
            theme: Theme::default(),
            clavier: Clavier::default(),
            essai: Edition::default(),
            gestes: ReglagesGestes::default(),
            onglet_interface: 0,
            credits: Default::default(),
            acces: false,
            racine: None,
            fichier_reglages: None,
            dossier: None,
            interne: None,
            lu: None,
            atelier: Atelier::default(),
            noyau: Noyau::default(),
            fenetres: Fenetres::default(),
            releve: 0.0,
            suites: 0,
            a_livrer: false,
            deplie: None,
            replies: Vec::new(),
            atelier_ouvert: false,
            dernier: Side::Start,
            mixage: false,
            table: mixage::Table::default(),
            demarrer: Default::default(),
            volet: None,
            ancre: Rect::default(),
            hauteur_volet: 0.0,
            applets: Vec::new(),
            dessus: Vec::new(),
            replier: false,
            selection: false,
            deselectionner: false,
            arriere_plan: false,
            pilote_memorise: false,
            pilote_arme: false,
            heure: None,
            batterie: None,
            scrolls: Scrolls::new(),
        }
    }

    /// Vrai s'il faut redessiner sans attendre un événement.
    pub fn animating(&self) -> bool {
        self.shell.animating() || self.clavier.anime() || (self.mixage && son::bouge())
    }

    /// Les réglages de l'interface à enregistrer.
    pub fn reglages(&self) -> Reglages {
        Reglages {
            theme: self.theme,
            clavier: self.clavier.reglages,
            gestes: self.gestes,
            son: son::reglages(),
            pilote_memorise: self.pilote_memorise,
            pilote_arme: self.pilote_memorise && crate::pilote::arme(),
        }
    }

    /// Applique des réglages relus.
    pub fn appliquer(&mut self, r: Reglages) {
        self.theme = r.theme;
        self.clavier.reglages = r.clavier;
        self.gestes = r.gestes;
        son::appliquer(r.son);
        self.pilote_memorise = r.pilote_memorise;
        self.pilote_arme = r.pilote_arme;
    }

    fn panel(&self, s: Side) -> &crate::shell::Panel {
        if s == Side::Start {
            &self.shell.start
        } else {
            &self.shell.end
        }
    }

    /// Le panneau `p` est-il ouvert ?
    pub fn ouvert(&self, p: Panneau) -> bool {
        PANNEAUX.iter().find(|e| e.0 == p).is_some_and(|e| self.contenus[cote(e.1)] == Some(p) && self.panel(e.1).open)
    }

    /// Ouvre ce panneau, ou referme son côté s'il le montre déjà.
    pub fn basculer(&mut self, p: Panneau) {
        let Some(&(_, side, _, _)) = PANNEAUX.iter().find(|e| e.0 == p) else { return };
        let ouvert = self.ouvert(p);
        self.contenus[cote(side)] = Some(p);
        self.dernier = side;
        let panel = if side == Side::Start { &mut self.shell.start } else { &mut self.shell.end };
        panel.open = !ouvert;
    }

    /// Le geste Retour : referme ce qui est ouvert par-dessus, du plus proche au plus lointain,
    /// puis sort du plein écran. Sans rien à refermer, Reflow passe à l'arrière-plan.
    pub fn retour(&mut self) {
        if !self.dessus.is_empty() {
            self.dessus.clear();
            self.replier = true;
            return;
        }
        if self.fenetres.refermer() {
            return;
        }
        if std::mem::take(&mut self.selection) {
            self.deselectionner = true;
            return;
        }
        if self.clavier.ouvert() {
            self.clavier.fermer();
            return;
        }
        if std::mem::take(&mut self.mixage) | self.volet.take().is_some() | std::mem::take(&mut self.demarrer.ouvert) {
            return;
        }
        if self.fenetres.quitter_plein() {
            return;
        }
        let autre = if self.dernier == Side::Start { Side::End } else { Side::Start };
        for side in [self.dernier, autre] {
            if side == Side::End && self.shell.end.open && std::mem::take(&mut self.credits.ouvert) {
                return;
            }
            let panel = if side == Side::Start { &mut self.shell.start } else { &mut self.shell.end };
            if std::mem::take(&mut panel.open) {
                return;
            }
        }
        self.arriere_plan = true;
    }

    fn frappes(&mut self, cx: &mut Cx, zone: Rect, dt: f32) {
        for f in self.clavier.saisir(cx, zone, dt) {
            // Entrée referme le clavier
            if self.clavier.cible != Some(ESSAI) {
                cx.ui.saisie.frappes.push(f);
            } else if self.essai.appliquer(f) {
                self.clavier.fermer();
            }
        }
    }

    /// Dit aux champs des modules lequel a le clavier.
    fn preter_clavier(&mut self, cx: &mut Cx) {
        if std::mem::take(&mut self.deselectionner) {
            cx.ui.saisie.lacher();
        }
        let (s, cible) = (&mut cx.ui.saisie, self.clavier.cible.filter(|c| *c != ESSAI));
        if s.cible != cible {
            s.frappes.clear();
            s.cible = cible;
        }
        (s.vu, s.fini) = (false, false);
        s.clavier = if self.clavier.reglages.flottant { self.clavier.zone() } else { Rect::default() };
    }

    /// Après le dessin : ouvre le clavier pour le champ qu'on vient de toucher, le ferme si Entrée
    /// l'a rendu ou si son champ n'est plus là. Un menu ou une question le ferme aussi : flottant,
    /// il les cacherait.
    fn suivre_clavier(&mut self, cx: &mut Cx) {
        let s = &mut cx.ui.saisie;
        if let Some(k) = s.demande.take() {
            self.clavier.ouvrir(k);
        } else if s.cible.is_some() && s.cible == self.clavier.cible && (s.fini || !s.vu) {
            self.clavier.fermer();
        } else if self.clavier.ouvert() && (!self.dessus.is_empty() || self.fenetres.menu_ouvert()) {
            self.clavier.fermer();
        } else {
            return;
        }
        crate::android::reveiller();
    }

    pub fn frame(&mut self, cx: &mut Cx, screen: Rect, dt: f32) -> Scene {
        self.suivre_dossier();
        cx.text.renouveler();
        cx.theme = self.theme;
        cx.ui.reglages_gestes = self.gestes;
        self.mettre_en_place();
        // Une fenêtre fermée ne laisse pas son défilement à celle qui prendra son numéro
        for f in std::mem::take(&mut self.noyau.fermees) {
            cx.ui.oublier(f, &mut self.scrolls);
        }
        // La barre de l'application, tout en bas
        // Une fenêtre en plein écran la cache, et les panneaux aussi : ils reviennent après elle
        let plein = self.fenetres.plein();
        let hb = if plein { 0.0 } else { cx.commande().min(screen.h / 4.0) };
        let barre = Rect::new(screen.x, screen.bottom() - hb, screen.w, hb);
        let screen = Rect::new(screen.x, screen.y, screen.w, screen.h - hb);
        // Le clavier ouvert prend le bas de l'écran, ou flotte par-dessus ; ses frappes
        // vont au champ qui a le focus
        let (screen, zone_clavier) = self.clavier.reserver(cx, screen);
        let flottant = self.clavier.reglages.flottant;
        self.preter_clavier(cx);
        // Taper sur le clavier flottant ne touche pas la fenêtre qui est dessous
        cx.ui.couvrir(self.clavier.zone());
        self.fenetres.couverte = self.mixage || self.volet.is_some() || self.demarrer.ouvert || !self.dessus.is_empty();
        if !flottant {
            self.frappes(cx, zone_clavier, dt);
        }
        let l = self.shell.layout(screen, dt);
        let espace = if plein { screen } else { l.workspace };
        self.espace(cx, espace);
        if !plein {
            self.barre(cx, barre);
            for side in [Side::Start, Side::End] {
                self.panneau(cx, &l, side);
            }
            self.poignees(cx, &l, screen);
            self.montrer_volet(cx, screen);
            self.montrer_demarrer(cx, screen);
        } else {
            (self.volet, self.mixage, self.demarrer.ouvert) = (None, false, false);
            self.applets.clear();
        }
        self.dessus = crate::dessus::montrer(cx, &mut self.scrolls, screen, std::mem::take(&mut self.replier));
        self.suivre_clavier(cx);
        self.selection = cx.ui.selection_visible();
        // Flottant, le clavier déclare ses touches en dernier : elles passent devant tout
        if flottant {
            // Le champ d'essai, lui, a déjà dit où il est
            if self.clavier.cible != Some(ESSAI) {
                (self.clavier.ancre, self.clavier.aise) = (cx.ui.saisie.ancre, cx.ui.saisie.aise);
            }
            let zone = self.clavier.placer(cx);
            self.frappes(cx, zone, dt);
        }
        self.clavier.dessiner(cx);
        crate::potentiometre::dessus(cx);
        crate::gestes::dessiner_retour(cx);
        self.noyau.disposition = self.fenetres.ecrire();
        self.relever(cx, dt);
        // Rien sous l'interface : les surfaces graphiques sont dans les fenêtres
        Scene { workspace: espace, vues: Vec::new(), fond: cx.couleurs().fond, color: [0.0; 3], tint: 0.0 }
    }

    /// Enregistre les états une fois le doigt levé, puis encore aux deux images suivantes : un
    /// module n'apprend qu'alors ce qui a été choisi dans un menu ou une question. Un module qui
    /// change tout seul, au plus toutes les cinq secondes.
    fn relever(&mut self, cx: &Cx, dt: f32) {
        self.releve += dt;
        if cx.ui.agite() {
            self.suites = 3;
        }
        if cx.ui.doigts() == 0 && (self.suites > 0 || self.releve > 5.0) {
            self.suites = self.suites.saturating_sub(1);
            self.releve = 0.0;
            self.noyau.enregistrer();
        }
    }

    /// L'espace de travail : les fenêtres.
    fn espace(&mut self, cx: &mut Cx, r: Rect) {
        let etape = self.atelier.suivi().etape;
        if self.fenetres.montrer(cx, &mut self.scrolls, &mut self.noyau, r, etape.as_deref()) {
            self.demander();
        }
    }

    /// La barre de l'application : le menu démarrer à gauche ; le son, la batterie et l'heure à
    /// droite ; les fenêtres et les applets entre les deux.
    fn barre(&mut self, cx: &mut Cx, r: Rect) {
        if r.h < 1.0 {
            return;
        }
        let (d, col) = (cx.dp, cx.couleurs());
        cx.ui.region_add(BARRE, r, crate::ui::Sense::Sink);
        cx.dl.rrect(r, 0.0, col.surface);
        cx.dl.rrect(Rect::new(r.x, r.y, r.w, d.max(1.0)), 0.0, col.ligne);
        // L'icône de Reflow déplie le menu démarrer, où sont aussi les panneaux
        let case = Rect::new(r.x, r.y, r.h, r.h);
        let touchee = cx.pastille_plate(sub_id(PASTILLES, 0), case, Icon::Reflow, self.demarrer.ouvert);
        // Toucher le reste de la barre le referme
        let ailleurs = |(x, y): &(f32, f32)| r.contains(*x, *y) && !case.contains(*x, *y);
        if self.demarrer.ouvert && cx.ui.appuis().iter().any(ailleurs) {
            self.demarrer.ouvert = false;
            crate::android::reveiller();
        }
        if touchee {
            self.demarrer.basculer();
            (self.volet, self.mixage) = (None, false);
            self.clavier.fermer();
            crate::android::reveiller();
        }
        // À droite : la batterie, puis l'heure tout au bord
        let mut x = r.right() - cx.pad();
        if let Some((h, m)) = self.heure {
            let s = format!("{h:02}:{m:02}");
            x -= cx.measure(&s, 15.0);
            cx.text_at(x, r.cy(), &s, 15.0, col.texte);
            x -= cx.pad();
        }
        if let Some((niveau, charge)) = self.batterie {
            let s = format!("{niveau} %");
            x -= cx.measure(&s, 13.0);
            cx.text_at(x, r.cy(), &s, 13.0, col.pale);
            let ic = (r.h * 0.5).round();
            x -= ic + 4.0 * d;
            cx.icon(Rect::new(x, r.cy() - ic / 2.0, ic, ic), Icon::Batterie { niveau, charge }, col.texte);
            x -= cx.pad();
        }
        // Le haut-parleur ouvre la table de mixage
        x -= r.h;
        let (case, icone) = (Rect::new(x, r.y, r.h, r.h), if son::muet() { Icon::Muet } else { Icon::Son });
        if cx.pastille_plate(sub_id(PASTILLES, 1), case, icone, self.mixage) {
            self.basculer_mixage();
        }
        if self.mixage {
            self.ancre = case;
        }
        let debut = r.x + r.h + cx.pad();
        // Les applets des modules, dans la moitié droite de ce qui reste
        let limite = debut + (x - debut) / 2.0;
        self.applets.clear();
        for (i, a) in self.noyau.applets().into_iter().enumerate() {
            let (ic, pad) = ((r.h * 0.45).round(), (cx.pad() * 0.5).round());
            let mot = cx.measure(&a.mot, 14.0).min(160.0 * d * cx.theme.texte);
            let w = ic + 2.0 * pad + if a.mot.is_empty() { 0.0 } else { mot + pad };
            if x - w < limite {
                break;
            }
            x -= w;
            let (case, k) = (Rect::new(x, r.y, w, r.h), sub_id(APPLETS, i));
            let ouvert = self.volet.as_ref() == Some(&a.qui);
            if cx.ui.click(k, case, None) {
                (self.volet, self.hauteur_volet) = (if ouvert { None } else { Some(a.qui.clone()) }, 0.0);
                self.mixage = false;
                self.clavier.fermer();
            }
            if ouvert || cx.ui.pressed(k) {
                cx.dl.rrect(case.inset(3.0 * d), cx.theme.rayon(r.h) * 0.5, col.puce);
            }
            if ouvert {
                self.ancre = case;
            }
            cx.icon(Rect::new(x + pad, r.cy() - ic / 2.0, ic, ic), a.icone, col.accent);
            cx.clip(Some(Rect::new(x, r.y, w - pad, r.h)));
            cx.text_at(x + 2.0 * pad + ic, r.cy(), &a.mot, 14.0, col.texte);
            cx.clip(None);
            self.applets.push((a.qui, a.mot, case));
        }
        // Entre les deux, en Free flow, la barre des tâches
        self.fenetres.taches(cx, &self.noyau, Rect::new(debut, r.y, (x - debut).max(0.0), r.h));
    }

    fn montrer_demarrer(&mut self, cx: &mut Cx, r: Rect) {
        if !self.demarrer.ouvert {
            return;
        }
        let panneaux = PANNEAUX.map(|(p, _, icone, titre)| (icone, titre, self.ouvert(p)));
        let choix = self.demarrer.montrer(cx, &mut self.scrolls, r, &self.noyau.modeles(), &self.noyau.recents, &panneaux);
        let Some(choix) = choix else { return };
        self.demarrer.ouvert = false;
        if let crate::demarrer::Choix::Panneau(i) = choix {
            self.basculer(PANNEAUX[i].0);
        } else if let crate::demarrer::Choix::Ouvrir(nom) = choix {
            match self.noyau.ouvrir(&nom) {
                Ok(n) => {
                    let c = (nom, n);
                    let place = self.noyau.place(&c);
                    self.fenetres.amener(&Vue::Module(c), place);
                }
                Err(e) => crate::android::log(&format!("{nom} : {e}")),
            }
        }
        crate::android::reveiller();
    }

    fn basculer_mixage(&mut self) {
        (self.mixage, self.volet, self.hauteur_volet) = (!self.mixage, None, 0.0);
        self.clavier.fermer();
        crate::android::reveiller();
    }

    /// Le volet ouvert, celui d'un applet ou la table de mixage, au-dessus de la barre : aussi
    /// haut que ce qu'il montre, dans la limite de `r`.
    fn montrer_volet(&mut self, cx: &mut Cx, r: Rect) {
        if !self.mixage && self.volet.is_none() {
            return;
        }
        // L'applet a été retiré, ou son module s'est arrêté ; toucher à côté referme aussi
        let retire = self.volet.as_ref().is_some_and(|c| !self.applets.iter().any(|a| a.0 == *c));
        if retire || cx.ui.click(sub_id(VOLET, 0), r, None) {
            (self.volet, self.mixage) = (None, false);
            crate::android::reveiller();
            return;
        }
        let (d, col) = (cx.dp, cx.couleurs());
        let marge = 6.0 * d;
        let w = (320.0 * d * cx.theme.texte).min(r.w - 2.0 * marge);
        // Sous le volet d'un exemplaire sans fenêtre, de quoi la rouvrir
        let sans = self.volet.clone().filter(|c| self.noyau.sans_fenetre(c));
        let bas = if sans.is_some() { cx.commande() } else { 0.0 };
        let h = (self.hauteur_volet.max(64.0 * d) + bas).min(r.h * 0.7);
        let x = (self.ancre.right() - w).min(r.right() - w - marge).max(r.x + marge);
        let m = Rect::new(x.round(), (r.bottom() - h - marge).round(), w, h.round());
        cx.ui.region_add(sub_id(VOLET, 1), m, crate::ui::Sense::Sink);
        let lien = Rect::new(m.x, m.bottom() - bas, m.w, bas);
        if let Some(c) = sans.as_ref().filter(|_| cx.ui.click(sub_id(VOLET, 2), lien, None)) {
            self.noyau.rouvrir(c);
            self.fenetres.amener(&Vue::Module(c.clone()), self.noyau.place(c));
            self.volet = None;
            crate::android::reveiller();
            return;
        }
        cx.dl.shadow(Rect::new(m.x, m.y + 2.0 * d, m.w, m.h), 10.0 * d, 10.0 * d, col.ombre);
        cx.dl.rrect(Rect::new(m.x - d, m.y - d, m.w + 2.0 * d, m.h + 2.0 * d), 11.0 * d, col.ligne);
        cx.dl.rrect(m, 10.0 * d, col.surface);
        if sans.is_some() {
            if cx.ui.pressed(sub_id(VOLET, 2)) {
                cx.dl.rrect(lien.inset(3.0 * d), 8.0 * d, col.puce);
            }
            cx.dl.rrect(Rect::new(lien.x, lien.y, lien.w, d.max(1.0)), 0.0, col.ligne);
            cx.centered(lien, "Ouvrir la fenêtre", 15.0, col.accent);
        }
        let m = Rect::new(m.x, m.y, m.w, m.h - bas);
        let hauteur = match self.volet.clone() {
            Some(c) => self.noyau.volet(cx, &mut self.scrolls, &c, m),
            None => self.table.montrer(cx, &mut self.scrolls, m),
        };
        if let Some(h) = hauteur {
            // La hauteur juste, dès l'image suivante
            if (h - self.hauteur_volet).abs() > 0.5 {
                self.hauteur_volet = h;
                crate::android::reveiller();
            }
        }
    }

    /// Le panneau d'un côté : cadre, en-tête avec ✕, puis son contenu.
    fn panneau(&mut self, cx: &mut Cx, l: &Layout, side: Side) {
        let (panel, r) = if side == Side::Start { (&self.shell.start, l.start) } else { (&self.shell.end, l.end) };
        let k = cote(side);
        let Some(p) = self.contenus[k].filter(|_| panel.anim > 0.0) else { return };
        // Le cadre, et le trait sur la frontière avec l'espace de travail
        cx.ui.region_add(sub_id(id("panneau"), k), r, crate::ui::Sense::Sink);
        let (d, col, h) = (cx.dp, cx.couleurs(), cx.commande());
        cx.dl.rrect(r, 0.0, col.surface);
        let t = d.max(1.0);
        let bord = match (side, l.landscape) {
            (Side::Start, true) => Rect::new(r.right() - t, r.y, t, r.h),
            (Side::End, true) => Rect::new(r.x, r.y, t, r.h),
            (Side::Start, false) => Rect::new(r.x, r.bottom() - t, r.w, t),
            (Side::End, false) => Rect::new(r.x, r.y, r.w, t),
        };
        cx.dl.rrect(bord, 0.0, col.ligne);
        // L'en-tête : les onglets à gauche, ✕ à droite
        let head = h + 12.0 * d;
        let fermer = Rect::new(r.right() - h - 6.0 * d, r.y + 6.0 * d, h, h);
        if cx.ui.click(sub_id(id("fermer-panneau"), k), fermer, None) {
            if side == Side::Start {
                self.shell.start.open = false;
            } else {
                self.shell.end.open = false;
            }
        }
        cx.dl.rrect(fermer, cx.theme.rayon(h), col.puce);
        cx.icon(fermer.inset(h * 0.25), Icon::Close, col.texte);
        cx.dl.rrect(Rect::new(r.x, r.y + head - d, r.w, d.max(1.0)), 0.0, col.ligne);
        let onglets = Rect::new(r.x + 12.0 * d, r.y + 6.0 * d, r.w - h - 30.0 * d, h);
        let corps = Rect::new(r.x, r.y + head, r.w, r.h - head);
        self.contenu_panneau(cx, p, onglets, corps);
    }

    /// Le contenu de chaque panneau.
    fn contenu_panneau(&mut self, cx: &mut Cx, p: Panneau, onglets: Rect, corps: Rect) {
        match p {
            Panneau::Modules => self.modules(cx, onglets, corps),
            Panneau::Interface => self.interface(cx, onglets, corps),
        }
    }

    /// Où l'atelier travaille ; rien tant qu'Android n'a pas donné les dossiers.
    pub fn lieux(&self) -> Option<Lieux> {
        Some(Lieux { interne: self.interne.clone()?, programmes: crate::atelier::dossier_programmes()?, partage: self.dossier.clone()? })
    }

    /// Les icônes du dossier de Reflow et les descriptifs des modules ; il change quand l'accès aux
    /// fichiers est donné.
    fn suivre_dossier(&mut self) {
        let (Some(partage), Some(interne)) = (&self.dossier, &self.interne) else { return };
        let neuf = self.lu.as_ref() != Some(partage);
        if neuf {
            self.lu = Some(partage.clone());
        }
        crate::icones::suivre(partage, interne, neuf);
        if crate::descriptif::suivre(&partage.join("modules"), neuf) {
            self.noyau.decrire();
        }
        crate::guet::tenir(partage);
    }

    /// Tous les modules, ou un seul.
    fn compiler(&self, seul: Option<String>) -> Result<(), String> {
        let l = self.lieux().ok_or("les dossiers de l'application ne sont pas connus")?;
        self.atelier.lancer(l, seul, crate::android::reveiller)
    }

    /// Compile et charge, ou le fera dès que l'atelier sera libre.
    fn demander(&mut self) {
        if self.atelier.suivi().etape.is_some() {
            self.a_livrer = true;
        } else if let Err(e) = self.compiler(None) {
            crate::android::log(&format!("atelier : {e}"));
        }
    }

    /// Donne au noyau ce que l'atelier vient de compiler. Entre deux images : aucun module
    /// n'est alors en train de travailler dans ce fil.
    fn mettre_en_place(&mut self) {
        let Some(l) = self.lieux() else { return };
        crate::compilation::situer(&l.sources());
        if self.noyau.retrouver(&l.espace()) {
            if let Some(f) = Fenetres::lire(&self.noyau.disposition) {
                self.fenetres = f;
            }
            self.noyau.retrouver_versions(&l.versions(), &l.modules());
            // Ce qui a arrêté Reflow la dernière fois : la note s'efface une fois retenue
            if let Some(c) = l.interne.exists().then(|| crate::pannes::constat(&l.interne)).flatten() {
                self.noyau.constater(c);
                self.noyau.enregistrer();
                crate::pannes::oublier(&l.interne);
            }
            self.noyau.relancer_tous(&l);
        }
        let (livraisons, fini) = self.atelier.prendre();
        if let Some(noms) = self.atelier.attendus() {
            self.noyau.attendre(&noms);
        }
        for x in livraisons {
            self.noyau.livrer(x, &l.outils());
        }
        if fini {
            // Un dossier qui ne se lit plus ne fait pas oublier ses modules
            if l.sources().is_dir() {
                self.noyau.oublier(|nom| l.sources().join(nom).exists());
            }
            self.noyau.enregistrer();
            let _ = std::fs::write(l.partage.join("atelier.txt"), self.atelier.suivi().texte() + &self.noyau.texte());
            let pourquoi = self.atelier.suivi().erreur;
            self.noyau.abandonner(pourquoi.as_deref().unwrap_or("Le dossier de ce module n'existe plus."));
        }
        if self.atelier.libre() {
            if self.a_livrer {
                self.a_livrer = false;
                self.demander();
            } else if !self.noyau.a_compiler.is_empty() {
                let nom = self.noyau.a_compiler.remove(0);
                if let Err(e) = self.compiler(Some(nom)) {
                    self.noyau.abandonner(&e);
                }
            }
        }
    }

    /// Le panneau Modules : une ligne par module, qui se déplie sur son détail. Un seul à la
    /// fois, plus ceux qui ont un problème.
    fn modules(&mut self, cx: &mut Cx, onglets: Rect, corps: Rect) {
        let couleur = cx.couleurs().texte;
        cx.text_at(onglets.x, onglets.cy(), "Modules", 17.0, couleur);
        let scroll = id("corps-modules");
        let mut b = cx.body(scroll, corps, &self.scrolls);
        let s = self.atelier.suivi();
        let libelle = match &s.etape {
            Some(e) => format!("En cours : {e}…"),
            None => "Compiler et charger".to_string(),
        };
        if cx.button(&mut b, sub_id(scroll, 0), &libelle) && s.etape.is_none() {
            if let Err(e) = self.compiler(None) {
                crate::android::log(&format!("atelier : {e}"));
            }
        }
        if let Some(e) = &s.erreur {
            cx.section(&mut b, "ERREUR");
            cx.paragraph(&mut b, e);
        }
        if let Some(a) = &self.noyau.arret {
            cx.section(&mut b, "DERNIER ARRÊT");
            a.lines().for_each(|l| cx.paragraph(&mut b, l));
        }
        // Ce qui ne va pas d'abord, déjà déplié
        let mut vues = self.noyau.vues();
        vues.sort_by_key(|m| (!m.probleme(), crate::demarrer::plier(&m.titre)));
        self.replies.retain(|n| vues.iter().any(|m| m.nom == *n && m.probleme()));
        for m in &vues {
            let base = sub_id(id("module"), id(&m.nom) as usize);
            let ouvert = if m.probleme() { !self.replies.contains(&m.nom) } else { self.deplie.as_ref() == Some(&m.nom) };
            let version = if m.version.is_empty() { String::new() } else { format!("v{}", m.version) };
            let entete = Entete { icone: Some(Icon::Module(id(&m.nom))), titre: &m.titre, suite: &version, etat: &m.etat(), alerte: m.probleme() };
            if cx.entete(&mut b, sub_id(base, 0), entete, ouvert) {
                if !m.probleme() {
                    self.deplie = (!ouvert).then(|| m.nom.clone());
                } else if ouvert {
                    self.replies.push(m.nom.clone());
                } else {
                    self.replies.retain(|n| *n != m.nom);
                }
                crate::android::reveiller();
            }
            if ouvert {
                self.module(cx, &mut b, m, base);
            }
        }
        let k = sub_id(scroll, 1);
        let etat = if s.outils.is_none() { "outils à installer" } else { "" };
        if cx.entete(&mut b, k, Entete { titre: "Atelier", etat, ..Entete::default() }, self.atelier_ouvert) {
            self.atelier_ouvert = !self.atelier_ouvert;
            crate::android::reveiller();
        }
        if self.atelier_ouvert {
            cx.paragraph(&mut b, s.outils.as_deref().unwrap_or("Les outils s'installent à la première compilation."));
            if let Some(l) = self.dossier.as_ref() {
                cx.paragraph(&mut b, &format!("Sources des modules : {}", l.join("modules").display()));
            }
            if vues.iter().any(|m| m.charge) && cx.liens(&mut b, sub_id(k, 1), &["Décharger tous les modules"]).is_some() {
                self.noyau.decharger();
            }
        }
        cx.body_end(b, &mut self.scrolls);
    }

    /// Le détail d'un module : ce qu'en dit l'atelier, ses exemplaires, sa version précédente. En
    /// ouvrir une fenêtre se fait depuis l'Accueil.
    fn module(&mut self, cx: &mut Cx, b: &mut Body, m: &VueModule, base: Id) {
        if let Some(e) = &m.erreur {
            e.lines().for_each(|l| cx.paragraph(b, l));
        }
        if let Some(f) = &m.faute {
            cx.paragraph(b, &format!("{f}."));
        }
        let d = &m.descriptif;
        if !d.description.is_empty() {
            cx.paragraph(b, &d.description);
        }
        let signe: Vec<String> = [("Auteur", &d.auteur), ("Licence", &d.licence)].into_iter().filter(|x| !x.1.is_empty()).map(|(quoi, t)| format!("{quoi} : {t}")).collect();
        if !signe.is_empty() {
            cx.paragraph(b, &signe.join(" · "));
        }
        if !m.pieces.is_empty() {
            cx.paragraph(b, &format!("Pièces : {}.", m.pieces.join(", ")));
        }
        if !m.dit.is_empty() && m.dit != INCHANGE {
            cx.paragraph(b, &m.dit);
        }
        for e in &m.exemplaires {
            let mut liens = Vec::new();
            if let Some(p) = &e.panne {
                let mut l = p.lines();
                cx.paragraph(b, &format!("{}. En panne : {}", e.numero, l.next().unwrap_or_default()));
                // Sa fenêtre, s'il en a une, dit la suite, le relance et le ferme
                if !e.fenetre {
                    l.for_each(|l| cx.paragraph(b, l));
                    liens.extend(["Relancer", "Relancer sans son état"]);
                }
            } else if e.en_marche {
                let quoi = if e.ligne.is_empty() { "En marche" } else { e.ligne.as_str() };
                cx.paragraph(b, &format!("{}. {quoi}", e.numero));
                if let Some(x) = &e.refus {
                    cx.paragraph(b, &format!("Découpage refusé : {x}."));
                }
                e.refuses.iter().flat_map(|x| x.lines()).for_each(|l| cx.paragraph(b, l));
            } else {
                cx.paragraph(b, &format!("{}. En attente du module, son état est gardé.", e.numero));
            }
            if e.sans {
                liens.push("Ouvrir la fenêtre");
            }
            if !e.fenetre {
                liens.push(if e.en_marche { "Arrêter" } else { "Fermer" });
            }
            let fait = match cx.liens(b, sub_id(base, 10 + e.numero as usize), &liens).map(|i| liens[i]) {
                Some("Fermer" | "Arrêter") => self.noyau.fermer(&m.nom, e.numero),
                Some("Ouvrir la fenêtre") => {
                    let c = (m.nom.clone(), e.numero);
                    self.noyau.rouvrir(&c);
                    let place = self.noyau.place(&c);
                    self.fenetres.amener(&Vue::Module(c), place);
                    Ok(())
                }
                Some(l) => self.noyau.relancer(&m.nom, e.numero, l == "Relancer"),
                None => Ok(()),
            };
            if let Err(e) = fait {
                crate::android::log(&format!("{} : {e}", m.nom));
            }
        }
        // La fenêtre d'une panne l'offre déjà
        let offert = m.exemplaires.iter().any(|e| e.fenetre && e.panne.is_some());
        if m.precedente && !offert && cx.liens(b, sub_id(base, 1), &["Version précédente"]).is_some() {
            match self.noyau.revenir(&m.nom) {
                Ok(()) => self.demander(),
                Err(e) => crate::android::log(&e),
            }
        }
    }

    /// Le panneau Préférences : l'apparence et le clavier, appliqués dès l'image suivante
    /// et enregistrés dans le fichier des réglages ; l'état de l'accès aux fichiers.
    fn interface(&mut self, cx: &mut Cx, onglets: Rect, corps: Rect) {
        cx.clip(Some(onglets));
        // Toucher un onglet quitte les crédits
        let choisi = if self.credits.ouvert { usize::MAX } else { self.onglet_interface };
        let touche = cx.tabs(id("onglets-interface"), onglets.x, onglets.y, &["Apparence", "Toucher", "Système"], choisi);
        cx.clip(None);
        if touche != usize::MAX {
            (self.onglet_interface, self.credits.ouvert) = (touche, false);
        }
        if self.credits.ouvert {
            let mut b = cx.body(crate::credits::CREDITS, corps, &self.scrolls);
            let remonter = self.credits.montrer(cx, &mut b);
            cx.body_end(b, &mut self.scrolls);
            if let Some(s) = self.scrolls.get_mut(&crate::credits::CREDITS) {
                s.0 = (s.0 - remonter).max(0.0);
            }
            return;
        }
        let scroll = sub_id(id("corps-interface"), self.onglet_interface);
        let mut b = cx.body(scroll, corps, &self.scrolls);
        match self.onglet_interface {
            0 => {
                cx.section(&mut b, "ESPACE DE TRAVAIL");
                cx.paragraph(&mut b, "Full flow : les fenêtres se partagent tout l'espace. Free flow : chacune flotte à sa place ; tirez sa barre pour la déplacer, sa poignée pour la redimensionner, touchez-la pour la passer devant.");
                let mut libre = self.fenetres.libre();
                cx.toggle(&mut b, sub_id(scroll, 8), "Free flow : fenêtres libres", &mut libre);
                if libre != self.fenetres.libre() {
                    self.fenetres.mettre_libre(libre);
                    crate::android::reveiller();
                }
                let t = &mut self.theme;
                cx.section(&mut b, "COMMANDES");
                let shown = format!("{:.0} dp", t.commande);
                cx.slider(&mut b, sub_id(scroll, 0), "Taille des commandes", &shown, &mut t.commande, 36.0, 64.0);
                t.commande = t.commande.round();
                let shown = format!("{:.0} %", t.arrondi * 100.0);
                cx.slider(&mut b, sub_id(scroll, 1), "Arrondi", &shown, &mut t.arrondi, 0.0, 1.0);
                let shown = if t.marge < 0.5 { "aplati".to_string() } else { format!("{:.0} dp", t.marge) };
                cx.slider(&mut b, sub_id(scroll, 2), "Marges", &shown, &mut t.marge, 0.0, 20.0);
                t.marge = t.marge.round();
                let shown = format!("{:.0} dp", t.padding);
                cx.slider(&mut b, sub_id(scroll, 3), "Padding", &shown, &mut t.padding, 4.0, 24.0);
                t.padding = t.padding.round();
                cx.section(&mut b, "LECTURE");
                let shown = format!("{:.0} %", t.texte * 100.0);
                cx.slider(&mut b, sub_id(scroll, 4), "Taille du texte", &shown, &mut t.texte, 0.85, 1.3);
                t.texte = (t.texte * 20.0).round() / 20.0;
                let shown = format!("{:.0} dp", t.ligne);
                cx.slider(&mut b, sub_id(scroll, 5), "Hauteur des lignes", &shown, &mut t.ligne, 40.0, 64.0);
                t.ligne = t.ligne.round();
                cx.section(&mut b, "COULEURS");
                cx.toggle(&mut b, sub_id(scroll, 6), "Thème sombre", &mut t.sombre);
                for (i, (nom, clair, fonce)) in ACCENTS.iter().enumerate() {
                    let teinte = if t.sombre { *fonce } else { *clair };
                    if cx.row(&mut b, sub_id(scroll, 10 + i), nom, Some(teinte), i == t.accent) {
                        t.accent = i;
                    }
                }
                if cx.button(&mut b, sub_id(scroll, 7), "Rétablir l'apparence") {
                    *t = Theme::default();
                }
            }
            1 => {
                let c = &mut self.clavier.reglages;
                cx.section(&mut b, "CLAVIER");
                for (i, disp) in Disposition::TOUTES.iter().enumerate() {
                    if cx.row(&mut b, sub_id(scroll, 20 + i), disp.nom(), None, *disp == c.disposition) {
                        c.disposition = *disp;
                    }
                }
                cx.section(&mut b, "TOUCHES");
                let shown = format!("{:.0} dp", c.touche);
                cx.slider(&mut b, sub_id(scroll, 0), "Hauteur des touches", &shown, &mut c.touche, 40.0, 64.0);
                c.touche = c.touche.round();
                let shown = format!("{:.0} ms", c.appui_long * 1000.0);
                cx.slider(&mut b, sub_id(scroll, 1), "Appui long (variantes)", &shown, &mut c.appui_long, 0.2, 0.8);
                c.appui_long = (c.appui_long * 100.0).round() / 100.0;
                cx.toggle(&mut b, sub_id(scroll, 2), "Aperçu des touches", &mut c.apercu);
                cx.toggle(&mut b, sub_id(scroll, 3), "Clavier flottant", &mut c.flottant);
                cx.section(&mut b, "ESSAI");
                clavier::champ(cx, &mut b, ESSAI, "Essayer le clavier…", &mut self.essai, &mut self.clavier);
                let g = &mut self.gestes;
                cx.section(&mut b, "GESTES");
                let shown = format!("{:.0} ms", g.appui * 1000.0);
                cx.slider(&mut b, sub_id(scroll, 30), "Du tap à l'appui", &shown, &mut g.appui, 0.15, 1.5);
                let shown = format!("{:.0} ms", g.appui_long * 1000.0);
                cx.slider(&mut b, sub_id(scroll, 31), "Appui long", &shown, &mut g.appui_long, 0.35, 4.0);
                let shown = format!("{:.0} dp", g.dist);
                cx.slider(&mut b, sub_id(scroll, 32), "Barre du curseur déporté", &shown, &mut g.dist, 24.0, 160.0);
                (g.appui, g.appui_long, g.dist) = ((g.appui * 100.0).round() / 100.0, (g.appui_long * 100.0).round() / 100.0, g.dist.round());
                *g = g.borner();
                cx.toggle(&mut b, sub_id(scroll, 33), "Montrer le geste en cours", &mut g.retour);
                if cx.button(&mut b, sub_id(scroll, 34), "Rétablir les gestes") {
                    *g = ReglagesGestes::default();
                }
            }
            _ => {
                cx.section(&mut b, "ACCÈS AUX FICHIERS");
                let acces = if self.acces {
                    "Accordé : l'application lit et écrit dans tout le stockage partagé."
                } else {
                    "Non accordé : Android le demande au lancement. En attendant, les réglages restent dans le dossier de l'application."
                };
                cx.paragraph(&mut b, acces);
                if let Some(r) = &self.racine {
                    cx.paragraph(&mut b, &format!("Racine du stockage : {}", r.display()));
                }
                cx.section(&mut b, "RÉGLAGES");
                let ou = match &self.fichier_reglages {
                    Some(f) => format!("Enregistrés dans {f}, un fichier texte qu'on peut modifier à la main."),
                    None => "Ces réglages ne sont pas enregistrés.".to_string(),
                };
                cx.paragraph(&mut b, &ou);
                cx.section(&mut b, "MESURE");
                let mut mesure = mesure::active();
                cx.toggle(&mut b, sub_id(scroll, 42), "Mesurer les images", &mut mesure);
                if mesure != mesure::active() {
                    mesure::activer(mesure);
                }
                if mesure {
                    let mut tout = mesure::tout();
                    cx.toggle(&mut b, sub_id(scroll, 43), "Tout redessiner, pour comparer", &mut tout);
                    if tout != mesure::tout() {
                        mesure::tout_redessiner(tout);
                    }
                    mesure::texte().lines().for_each(|l| cx.paragraph(&mut b, l));
                }
                cx.section(&mut b, "PILOTAGE");
                cx.paragraph(&mut b, "Laisser une autre application (Debian, par Termux) piloter celle-ci par le bus d'Android : toucher l'écran, ouvrir les panneaux, faire des captures. Chaque commande doit porter le jeton écrit dans pilote/jeton, à côté des réglages, tiré au hasard à chaque armement. Désarmé à chaque lancement, sauf si son armement est mémorisé.");
                let mut arme = crate::pilote::arme();
                cx.toggle(&mut b, sub_id(scroll, 40), "Piloter depuis Debian", &mut arme);
                if arme != crate::pilote::arme() {
                    if let Err(e) = crate::pilote::armer(arme, self.dossier.as_deref()) {
                        crate::android::log(&format!("pilotage : {e}"));
                    }
                }
                cx.toggle(&mut b, sub_id(scroll, 41), "Mémoriser l'armement", &mut self.pilote_memorise);
            }
        }
        if cx.liens(&mut b, sub_id(scroll, 50), &["Crédits"]).is_some() {
            self.credits.ouvrir();
            // Depuis le début, même s'ils ont déjà été lus
            self.scrolls.remove(&crate::credits::CREDITS);
            crate::android::reveiller();
        }
        cx.body_end(b, &mut self.scrolls);
    }

    /// Poignées de redimensionnement, sur la frontière de chaque panneau ouvert.
    fn poignees(&mut self, cx: &mut Cx, l: &Layout, screen: Rect) {
        let d = cx.dp;
        for (side, key, shown) in [(Side::Start, id("poignee-debut"), self.shell.start.anim), (Side::End, id("poignee-fin"), self.shell.end.anim)] {
            if shown < 1.0 {
                continue;
            }
            let band = self.shell.handle(l, side);
            if let Some(drag) = cx.ui.drag(key, band) {
                self.shell.resize(side, screen, drag.x, drag.y);
            }
            if cx.ui.double_tapped(key) {
                self.shell.reset_size(side, screen);
            }
            let color = if cx.ui.pressed(key) { cx.couleurs().accent } else { [0x6C, 0x6C, 0x80, 140] };
            let (long, thick) = (52.0 * d, 5.0 * d);
            let grip = if l.landscape {
                Rect::new(band.cx() - thick / 2.0, band.cy() - long / 2.0, thick, long)
            } else {
                Rect::new(band.cx() - long / 2.0, band.cy() - thick / 2.0, long, thick)
            };
            cx.dl.rrect(grip, thick / 2.0, color);
        }
    }

    /// L'état de l'application, pour la commande `etat` du pilote.
    pub fn decrire(&self) -> String {
        let mut r = String::new();
        for &(p, side, _, titre) in PANNEAUX.iter() {
            let cote = if side == Side::Start { "début" } else { "fin" };
            r += &format!("panneau {} ({cote}) {}\n", titre.to_lowercase(), if self.ouvert(p) { "ouvert" } else { "fermé" });
        }
        r += &self.atelier.suivi().texte();
        r += &self.noyau.texte();
        r += &format!("notification {}\n", crate::veille::resume());
        r += &format!("clavier {}\n", if self.clavier.cible.is_some() { "ouvert" } else { "fermé" });
        r
    }

    /// Les commandes du pilote propres à l'application (après ping, etat, capture,
    /// toucher, glisser) : `None` si la commande n'est pas d'ici. Une application tirée
    /// du modèle y ajoute les siennes, et les nomme dans `COMMANDES`.
    pub fn piloter(&mut self, m: &[String]) -> Option<Result<String, String>> {
        Some(match m[0].as_str() {
            "panneau" => (|| {
                let nom = m.get(1).ok_or("panneau <nom> [oui|non]")?;
                let &(p, ..) = PANNEAUX.iter().find(|e| crate::demarrer::plier(e.3) == crate::demarrer::plier(nom)).ok_or(format!("panneau inconnu : {nom}"))?;
                let voulu = match m.get(2).map(|s| s.as_str()) {
                    None => !self.ouvert(p),
                    Some("oui") => true,
                    Some("non") => false,
                    Some(v) => return Err(format!("« {v} » : oui ou non")),
                };
                if voulu != self.ouvert(p) {
                    self.basculer(p);
                }
                Ok(format!("panneau {nom} {}", if voulu { "ouvert" } else { "fermé" }))
            })(),
            "compiler" => self.compiler(None).map(|_| "compilation lancée ; suivre avec « modules »".to_string()),
            "modules" => Ok(self.atelier.suivi().texte() + &self.noyau.texte()),
            // Où toucher : chaque fenêtre, puis le centre de chacun de ses éléments
            "fenetres" => {
                match m.get(1).map(|s| s.as_str()) {
                    None => {}
                    Some("free") => self.fenetres.mettre_libre(true),
                    Some("full") => self.fenetres.mettre_libre(false),
                    Some(v) => return Some(Err(format!("« {v} » : full ou free"))),
                }
                let mut r = format!("{}\n", self.fenetres.ecrire());
                for p in self.fenetres.placees() {
                    let c = p.cadre;
                    r += &format!("fenetre {} {:?} : {:.0} {:.0} {:.0} {:.0}, titre {:.0} {:.0}\n", p.id, p.vue, c.x, c.y, c.w, c.h, p.barre.x + 20.0, p.barre.cy());
                    for (_, e) in self.noyau.elements().iter().filter(|(k, e)| e.surface != APPLET && matches!(&p.vue, Vue::Module(c) if c == k)) {
                        r += &format!("  {} {:.0} {:.0} {} « {} »\n", e.surface, e.rect.cx(), e.rect.cy(), e.sorte, e.libelle);
                    }
                }
                for (c, mot, q) in &self.applets {
                    r += &format!("applet {} {} : {:.0} {:.0} « {mot} »\n", c.0, c.1, q.cx(), q.cy());
                }
                for (_, e) in self.noyau.elements().iter().filter(|(k, e)| e.surface == APPLET && Some(k) == self.volet.as_ref()) {
                    r += &format!("  volet {:.0} {:.0} {} « {} »\n", e.rect.cx(), e.rect.cy(), e.sorte, e.libelle);
                }
                for (nom, q) in self.table.places.iter().filter(|_| self.mixage) {
                    r += &format!("  mixage {:.0} {:.0} {nom}\n", q.cx(), q.cy());
                }
                for (nom, q) in self.demarrer.places.iter().filter(|_| self.demarrer.ouvert) {
                    r += &format!("  demarrer {:.0} {:.0} « {nom} »\n", q.cx(), q.cy());
                }
                for (nom, q) in &self.dessus {
                    r += &format!("  dessus {:.0} {:.0} « {nom} »\n", q.cx(), q.cy());
                }
                Ok(r)
            }
            "applet" => (|| {
                let nom = m.get(1).ok_or("applet <module> [numéro]")?;
                let n = m.get(2).map_or(Ok(1), |v| v.parse().map_err(|_| format!("« {v} » : un nombre entier")))?;
                let c = (nom.clone(), n);
                if !self.applets.iter().any(|a| a.0 == c) {
                    return Err(format!("{nom} {n} n'a pas d'applet dans la barre"));
                }
                (self.volet, self.hauteur_volet) = (if self.volet.as_ref() == Some(&c) { None } else { Some(c) }, 0.0);
                self.mixage = false;
                Ok(if self.volet.is_some() { "volet ouvert" } else { "volet fermé" }.to_string())
            })(),
            "ouvrir" | "relancer" | "fermer" => (|| {
                let nom = m.get(1).ok_or(format!("{} <module>", m[0]))?;
                let entier = |i: usize| m.get(i).map_or(Ok(1), |v| v.parse::<u32>().map_err(|_| format!("« {v} » : un nombre entier")));
                let n = entier(2)?;
                match m[0].as_str() {
                    "ouvrir" => {
                        let deja = self.noyau.unique(nom);
                        self.noyau.ouvrir(nom)?;
                        if let Some(c) = deja {
                            let place = self.noyau.place(&c);
                            self.fenetres.amener(&Vue::Module(c), place);
                        }
                    }
                    "relancer" => self.noyau.relancer(nom, n, true)?,
                    _ => self.noyau.fermer(nom, n)?,
                }
                self.noyau.enregistrer();
                Ok(self.noyau.texte())
            })(),
            // Comme le bouton de la notification, et par le même chemin
            "arreter" => (|| {
                let n = m.get(2).map_or("1", |v| v.as_str());
                crate::veille::arreter(&format!("{} {n}", m.get(1).ok_or("arreter <module> [numéro]")?));
                Ok("arrêt demandé ; suivre avec « etat »".to_string())
            })(),
            "revenir" => (|| {
                self.noyau.revenir(m.get(1).ok_or("revenir <module>")?)?;
                self.demander();
                Ok("version précédente demandée ; suivre avec « modules »".to_string())
            })(),
            "plein" => (|| {
                let nom = m.get(1).ok_or("plein <module> [numéro]")?;
                let n = m.get(2).map_or(Ok(1), |v| v.parse().map_err(|_| format!("« {v} » : un nombre entier")))?;
                self.fenetres.prendre_plein(&(nom.clone(), n)).then(|| format!("{nom} {n} en plein écran")).ok_or(format!("{nom} {n} n'a pas de fenêtre"))
            })(),
            "mesure" => match m.get(1).map(|s| s.as_str()) {
                None => Ok(mesure::texte()),
                Some(v @ ("oui" | "non")) => {
                    mesure::activer(v == "oui");
                    Ok(if v == "oui" { "mesure commencée" } else { "mesure arrêtée" }.to_string())
                }
                Some(v @ ("tout" | "fenetre")) => {
                    mesure::tout_redessiner(v == "tout");
                    Ok(if v == "tout" { "tout se redessine à chaque image" } else { "chaque fenêtre se redessine à sa demande" }.to_string())
                }
                Some(v) => Err(format!("« {v} » : oui, non, tout ou fenetre")),
            },
            "son" => (|| {
                match &m[1..] {
                    [] => {}
                    [t] if t == "table" => self.basculer_mixage(),
                    // Le nom d'une entrée peut avoir des espaces
                    [voie @ .., v] if !voie.is_empty() => son::commander(&voie.join(" "), v)?,
                    _ => return Err("son [table | <voie> <volume>|muet|sonore]".to_string()),
                }
                Ok(format!("table de mixage {}\n{}", if self.mixage { "ouverte" } else { "fermée" }, son::etat()))
            })(),
            "manette" => crate::entrees::piloter(&m[1..]).map(|retour| {
                if retour {
                    self.retour();
                }
                crate::entrees::texte()
            }),
            "retour" => {
                self.retour();
                Ok(if self.arriere_plan { "à l'arrière-plan" } else { "refermé" }.to_string())
            }
            "decharger" => Ok(format!("modules déchargés : {}", self.noyau.decharger())),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::DrawList;
    use crate::text::Text;
    use crate::ui::Ui;

    #[test]
    fn un_panneau_s_ouvre_et_se_referme() {
        let mut app = App::new(1.5);
        assert!(!app.ouvert(Panneau::Interface));
        app.basculer(Panneau::Interface);
        assert!(app.ouvert(Panneau::Interface) && app.shell.end.open);
        app.basculer(Panneau::Interface);
        assert!(!app.ouvert(Panneau::Interface) && !app.shell.end.open);
    }

    #[test]
    fn le_panneau_ouvert_reduit_l_espace() {
        let (mut app, mut ui, mut text, mut dl) = (App::new(1.5), Ui::new(1.5), Text::new(), DrawList::default());
        let screen = Rect::new(0., 0., 1920., 1200.);
        app.basculer(Panneau::Interface);
        let mut s = None;
        for _ in 0..200 {
            dl.clear();
            let mut cx = Cx { ui: &mut ui, text: &mut text, dl: &mut dl, dp: 1.5, theme: Default::default() };
            s = Some(app.frame(&mut cx, screen, 0.016));
            ui.end_frame();
        }
        assert!(s.unwrap().workspace.w < 1700.);
    }
}
