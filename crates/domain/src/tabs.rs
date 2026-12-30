//! Les onglets d'une fenêtre : une liste ordonnée, jamais vide, avec un
//! onglet actif. Générique sur le contenu d'un onglet.

use thiserror::Error;

/// L'identifiant d'un onglet : unique dans sa liste et jamais réutilisé,
/// même après la fermeture de l'onglet. Sert de clé stable (la barre
/// d'onglets rend des clés `u64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

/// Un indice d'onglet qui n'existe pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("pas d'onglet à l'indice {0}")]
pub struct NoSuchTab(pub usize);

/// Le résultat d'une fermeture d'onglet.
#[must_use = "fermer le dernier onglet doit fermer la fenêtre"]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closed<T> {
    /// L'onglet retiré ; il en reste au moins un.
    Tab(T),
    /// C'était le dernier onglet : la fenêtre doit se fermer. Il reste en
    /// place, puisque la liste n'est jamais vide ; le contenu part avec la
    /// liste.
    Window,
}

/// Les onglets, dans l'ordre de la barre, et l'actif.
#[derive(Debug, Clone)]
pub struct Tabs<T> {
    /// Jamais vide.
    tabs: Vec<(TabId, T)>,
    /// Toujours un indice de `tabs`.
    active: usize,
    /// Le numéro du prochain identifiant.
    next_id: u64,
}

impl<T> Tabs<T> {
    /// Une liste d'un onglet, actif.
    pub fn new(first: T) -> Self {
        Self {
            tabs: vec![(TabId(0), first)],
            active: 0,
            next_id: 1,
        }
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Toujours `false` : la liste n'est jamais vide.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active_id(&self) -> TabId {
        self.tabs[self.active].0
    }

    pub fn active(&self) -> &T {
        &self.tabs[self.active].1
    }

    pub fn active_mut(&mut self) -> &mut T {
        &mut self.tabs[self.active].1
    }

    /// Les onglets dans l'ordre, avec leur identifiant.
    pub fn iter(&self) -> impl Iterator<Item = (TabId, &T)> {
        self.tabs.iter().map(|(id, t)| (*id, t))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (TabId, &mut T)> {
        self.tabs.iter_mut().map(|(id, t)| (*id, t))
    }

    /// L'indice de l'onglet `id`, s'il est encore ouvert.
    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|(tab, _)| *tab == id)
    }

    /// L'identifiant de l'onglet à `index`.
    pub fn id_at(&self, index: usize) -> Option<TabId> {
        self.tabs.get(index).map(|(id, _)| *id)
    }

    /// Ajoute `tab` juste après l'actif (comme Windows Terminal) et
    /// l'active. Rend son identifiant.
    pub fn push_after_active(&mut self, tab: T) -> TabId {
        let id = TabId(self.next_id);
        self.next_id += 1;
        self.active += 1;
        self.tabs.insert(self.active, (id, tab));
        id
    }

    pub fn activate(&mut self, index: usize) -> Result<(), NoSuchTab> {
        self.check(index)?;
        self.active = index;
        Ok(())
    }

    /// Active l'onglet suivant ; après le dernier, le premier.
    pub fn next(&mut self) {
        self.active = (self.active + 1) % self.tabs.len();
    }

    /// Active l'onglet précédent ; avant le premier, le dernier.
    pub fn previous(&mut self) {
        self.active = self.active.checked_sub(1).unwrap_or(self.tabs.len() - 1);
    }

    /// Active l'onglet numéro `n`, compté à partir de 1 (Ctrl+Alt+n).
    /// Au-delà du nombre d'onglets : le dernier, comme Ctrl+9 dans les
    /// navigateurs, mais pour tous les numéros (une touche fait toujours
    /// quelque chose). 0 n'est pas un numéro : le premier.
    pub fn go_to(&mut self, n: u8) {
        let index = usize::from(n).saturating_sub(1);
        self.active = index.min(self.tabs.len() - 1);
    }

    /// Déplace l'onglet à `from` pour qu'il soit à `to`. L'actif reste le
    /// même onglet (son indice peut changer).
    pub fn move_tab(&mut self, from: usize, to: usize) -> Result<(), NoSuchTab> {
        self.check(from)?;
        self.check(to)?;
        let active = self.active_id();
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.index_of(active).unwrap_or(0);
        Ok(())
    }

    /// Ferme l'onglet à `index` et le rend. Si c'était l'actif, celui de
    /// droite le remplace, sinon celui de gauche ; sinon l'actif reste le
    /// même onglet. Le dernier onglet n'est pas retiré : [`Closed::Window`].
    pub fn close(&mut self, index: usize) -> Result<Closed<T>, NoSuchTab> {
        self.check(index)?;
        if self.tabs.len() == 1 {
            return Ok(Closed::Window);
        }
        let (_, tab) = self.tabs.remove(index);
        if index < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        Ok(Closed::Tab(tab))
    }

    fn check(&self, index: usize) -> Result<(), NoSuchTab> {
        if index < self.tabs.len() {
            Ok(())
        } else {
            Err(NoSuchTab(index))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// Des onglets nommés « a », « b »… ; `active` : l'indice de l'actif.
    fn tabs(names: &[&'static str], active: usize) -> Tabs<&'static str> {
        let mut tabs = Tabs::new(names[0]);
        for name in &names[1..] {
            tabs.push_after_active(*name);
        }
        tabs.activate(active).expect("indice de test valide");
        tabs
    }

    fn names(tabs: &Tabs<&'static str>) -> Vec<&'static str> {
        tabs.iter().map(|(_, t)| *t).collect()
    }

    #[test]
    fn un_premier_onglet_actif() {
        let tabs = Tabs::new("a");
        assert_eq!(tabs.len(), 1);
        assert!(!tabs.is_empty());
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(*tabs.active(), "a");
    }

    #[test]
    fn active_mut_modifie_l_onglet_actif() {
        let mut tabs = tabs(&["a", "b"], 0);
        *tabs.active_mut() = "z";
        assert_eq!(names(&tabs), ["z", "b"]);
    }

    #[test]
    fn iter_mut_parcourt_dans_l_ordre() {
        let mut tabs = Tabs::new(1);
        tabs.push_after_active(2);
        tabs.push_after_active(3);
        for (_, t) in tabs.iter_mut() {
            *t *= 10;
        }
        let values: Vec<i32> = tabs.iter().map(|(_, t)| *t).collect();
        assert_eq!(values, [10, 20, 30]);
    }

    #[rstest]
    // Comme Windows Terminal : juste après l'actif, et il devient actif.
    #[case(&["a", "b", "c"], 0, &["a", "n", "b", "c"], 1)]
    #[case(&["a", "b", "c"], 1, &["a", "b", "n", "c"], 2)]
    #[case(&["a", "b", "c"], 2, &["a", "b", "c", "n"], 3)]
    fn un_nouvel_onglet_va_apres_l_actif_et_devient_actif(
        #[case] before: &[&'static str],
        #[case] active: usize,
        #[case] after: &[&'static str],
        #[case] new_active: usize,
    ) {
        let mut tabs = tabs(before, active);
        let id = tabs.push_after_active("n");
        assert_eq!(names(&tabs), after);
        assert_eq!(tabs.active_index(), new_active);
        assert_eq!(*tabs.active(), "n");
        assert_eq!(tabs.active_id(), id);
        assert_eq!(tabs.index_of(id), Some(new_active));
    }

    #[test]
    fn activer_un_indice() {
        let mut tabs = tabs(&["a", "b", "c"], 0);
        assert_eq!(tabs.activate(2), Ok(()));
        assert_eq!(*tabs.active(), "c");
    }

    #[test]
    fn activer_hors_limites_ne_change_rien() {
        let mut tabs = tabs(&["a", "b", "c"], 1);
        assert_eq!(tabs.activate(3), Err(NoSuchTab(3)));
        assert_eq!(tabs.active_index(), 1);
    }

    #[rstest]
    #[case(0, 1)]
    #[case(1, 2)]
    #[case(2, 0)]
    fn suivant_boucle(#[case] from: usize, #[case] to: usize) {
        let mut tabs = tabs(&["a", "b", "c"], from);
        tabs.next();
        assert_eq!(tabs.active_index(), to);
    }

    #[rstest]
    #[case(0, 2)]
    #[case(1, 0)]
    #[case(2, 1)]
    fn precedent_boucle(#[case] from: usize, #[case] to: usize) {
        let mut tabs = tabs(&["a", "b", "c"], from);
        tabs.previous();
        assert_eq!(tabs.active_index(), to);
    }

    #[test]
    fn suivant_et_precedent_avec_un_seul_onglet() {
        let mut tabs = Tabs::new("a");
        tabs.next();
        assert_eq!(tabs.active_index(), 0);
        tabs.previous();
        assert_eq!(tabs.active_index(), 0);
    }

    #[rstest]
    #[case(1, 0)]
    #[case(2, 1)]
    #[case(3, 2)]
    // Au-delà du nombre d'onglets : le dernier (Ctrl+9 des navigateurs,
    // étendu à tous les numéros).
    #[case(4, 2)]
    #[case(9, 2)]
    #[case(255, 2)]
    // 0 n'est pas un numéro d'onglet : le premier.
    #[case(0, 0)]
    fn aller_a_l_onglet_n(#[case] n: u8, #[case] index: usize) {
        let mut tabs = tabs(&["a", "b", "c"], 1);
        tabs.go_to(n);
        assert_eq!(tabs.active_index(), index);
    }

    #[rstest]
    // L'actif (« b ») reste le même onglet, où qu'il aille.
    #[case(1, 0, &["b", "a", "c", "d"], 0)]
    #[case(1, 3, &["a", "c", "d", "b"], 3)]
    // Un autre onglet passe de l'autre côté de l'actif.
    #[case(0, 2, &["b", "c", "a", "d"], 0)]
    #[case(3, 0, &["d", "a", "b", "c"], 2)]
    // Sans croiser l'actif.
    #[case(2, 3, &["a", "b", "d", "c"], 1)]
    #[case(2, 2, &["a", "b", "c", "d"], 1)]
    fn deplacer_un_onglet(
        #[case] from: usize,
        #[case] to: usize,
        #[case] after: &[&'static str],
        #[case] active: usize,
    ) {
        let mut tabs = tabs(&["a", "b", "c", "d"], 1);
        assert_eq!(tabs.move_tab(from, to), Ok(()));
        assert_eq!(names(&tabs), after);
        assert_eq!(tabs.active_index(), active);
        assert_eq!(*tabs.active(), "b");
    }

    #[rstest]
    #[case(4, 0, 4)]
    #[case(0, 4, 4)]
    fn deplacer_hors_limites_ne_change_rien(
        #[case] from: usize,
        #[case] to: usize,
        #[case] bad: usize,
    ) {
        let mut tabs = tabs(&["a", "b", "c", "d"], 1);
        assert_eq!(tabs.move_tab(from, to), Err(NoSuchTab(bad)));
        assert_eq!(names(&tabs), ["a", "b", "c", "d"]);
        assert_eq!(tabs.active_index(), 1);
    }

    #[rstest]
    // L'actif fermé : celui de droite le remplace, sinon celui de gauche.
    #[case(1, 1, "b", &["a", "c", "d"], "c")]
    #[case(3, 3, "d", &["a", "b", "c"], "c")]
    #[case(1, 0, "a", &["b", "c", "d"], "b")]
    // Un autre fermé : l'actif reste le même onglet.
    #[case(2, 0, "a", &["b", "c", "d"], "c")]
    #[case(2, 3, "d", &["a", "b", "c"], "c")]
    #[case(3, 0, "a", &["b", "c", "d"], "d")]
    #[case(0, 3, "d", &["a", "b", "c"], "a")]
    fn fermer_un_onglet(
        #[case] active: usize,
        #[case] index: usize,
        #[case] closed: &'static str,
        #[case] after: &[&'static str],
        #[case] new_active: &'static str,
    ) {
        let mut tabs = tabs(&["a", "b", "c", "d"], active);
        assert_eq!(tabs.close(index), Ok(Closed::Tab(closed)));
        assert_eq!(names(&tabs), after);
        assert_eq!(*tabs.active(), new_active);
    }

    #[test]
    fn fermer_le_dernier_onglet_ferme_la_fenetre() {
        let mut tabs = Tabs::new("a");
        let id = tabs.active_id();
        assert_eq!(tabs.close(0), Ok(Closed::Window));
        // L'onglet reste en place : la liste n'est jamais vide.
        assert_eq!(tabs.len(), 1);
        assert_eq!(*tabs.active(), "a");
        assert_eq!(tabs.active_id(), id);
    }

    #[test]
    fn fermer_hors_limites_ne_change_rien() {
        let mut tabs = tabs(&["a", "b"], 0);
        assert_eq!(tabs.close(2), Err(NoSuchTab(2)));
        assert_eq!(names(&tabs), ["a", "b"]);
        let mut seul = Tabs::new("a");
        assert_eq!(seul.close(1), Err(NoSuchTab(1)));
    }

    #[test]
    fn chaque_onglet_a_un_identifiant_unique() {
        let tabs = tabs(&["a", "b", "c"], 0);
        let ids: Vec<TabId> = tabs.iter().map(|(id, _)| id).collect();
        for (index, id) in ids.iter().enumerate() {
            assert_eq!(tabs.index_of(*id), Some(index));
            assert_eq!(tabs.id_at(index), Some(*id));
            assert_eq!(ids.iter().filter(|other| *other == id).count(), 1);
        }
        assert_eq!(tabs.id_at(3), None);
    }

    #[test]
    fn un_identifiant_suit_son_onglet_quand_il_bouge() {
        let mut tabs = tabs(&["a", "b", "c"], 0);
        let id = tabs.id_at(0).expect("un onglet");
        tabs.move_tab(0, 2).expect("indices valides");
        assert_eq!(tabs.index_of(id), Some(2));
    }

    #[test]
    fn un_identifiant_n_est_jamais_reutilise() {
        let mut tabs = tabs(&["a", "b"], 1);
        let closed = tabs.active_id();
        assert_eq!(tabs.close(1), Ok(Closed::Tab("b")));
        assert_eq!(tabs.index_of(closed), None);
        let new = tabs.push_after_active("c");
        assert_ne!(new, closed);
        assert!(new.0 > closed.0);
    }
}
