//! Machine d'état pure de détection automatique des jeux (Auto-Switch Gamer).
//! Découplée de Win32 et de Tauri pour des tests unitaires déterministes.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::core::ram::normalize_exe_name;
use crate::state::{default_true, UiMode};

/// Règle d'auto-switch configurée dans `settings.json` (`gamer.autoSwitchGames`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSwitchGame {
    pub exe: String,
    #[serde(default = "default_true")]
    pub enable_hud: bool,
    #[serde(default = "default_true")]
    pub run_boost: bool,
}

/// Normalise un nom ou chemin d'exécutable de jeu (minuscules, sans chemin ni `.exe`).
pub fn normalize_game_exe(raw: &str) -> String {
    normalize_exe_name(raw)
}

/// Nom canonique d'affichage (`foo.exe`) à partir d'une entrée utilisateur normalisée.
pub fn display_game_exe(raw: &str) -> String {
    let norm = normalize_game_exe(raw);
    if norm.is_empty() {
        String::new()
    } else {
        format!("{norm}.exe")
    }
}

/// Transition émise par `GameWatcherMachine::reconcile`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherTransition {
    /// Au moins un jeu listé vient de démarrer alors qu'aucune session n'était active.
    Entered {
        games: Vec<String>,
        enable_hud: bool,
        run_boost: bool,
    },
    /// L'ensemble des jeux listés actifs a évolué en cours de session (multi-jeux).
    GamesUpdated {
        games: Vec<String>,
        enable_hud: bool,
        run_boost: bool,
    },
    /// Tous les jeux listés sont fermés : restauration de l'état précédent.
    Exited {
        restore_ui_mode: UiMode,
        hide_hud: bool,
        restore_power_plan: bool,
    },
}

#[derive(Clone, Debug)]
struct ActiveSession {
    active_games: Vec<String>,
    previous_ui_mode: UiMode,
    hud_opened_by_watcher: bool,
    boost_ran: bool,
}

/// Machine d'état de l'auto-switch Gamer (zéro effet de bord).
#[derive(Debug, Default)]
pub struct GameWatcherMachine {
    session: Option<ActiveSession>,
}

impl GameWatcherMachine {
    pub fn new() -> Self {
        Self { session: None }
    }

    pub fn is_active(&self) -> bool {
        self.session.is_some()
    }

    pub fn active_games(&self) -> Vec<String> {
        self.session
            .as_ref()
            .map(|s| s.active_games.clone())
            .unwrap_or_default()
    }

    /// Met à jour le mode de restauration si l'utilisateur change manuellement `uiMode` en cours de jeu.
    pub fn notify_manual_mode_change(&mut self, mode: UiMode) {
        if let Some(session) = &mut self.session {
            session.previous_ui_mode = mode;
        }
    }

    /// Compare les processus actifs (noms déjà normalisés) avec la configuration `autoSwitchGames`
    /// et retourne l'éventuelle transition d'état à appliquer.
    pub fn reconcile(
        &mut self,
        running_normalized: &HashSet<String>,
        configured: &[AutoSwitchGame],
        current_ui_mode: UiMode,
        current_hud_visible: bool,
    ) -> Option<WatcherTransition> {
        let mut matched_names: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut any_enable_hud = false;
        let mut any_run_boost = false;

        let previous_active: HashSet<&str> = self
            .session
            .as_ref()
            .map(|s| s.active_games.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let mut newly_enable_hud = false;
        let mut newly_run_boost = false;

        for rule in configured {
            let norm = normalize_game_exe(&rule.exe);
            if norm.is_empty() || !running_normalized.contains(&norm) {
                continue;
            }
            let display = format!("{norm}.exe");
            any_enable_hud |= rule.enable_hud;
            any_run_boost |= rule.run_boost;
            if !previous_active.contains(display.as_str()) {
                newly_enable_hud |= rule.enable_hud;
                newly_run_boost |= rule.run_boost;
            }
            if seen.insert(norm) {
                matched_names.push(display);
            }
        }
        matched_names.sort();

        match &mut self.session {
            None => {
                if matched_names.is_empty() {
                    return None;
                }
                let hud_opened_by_watcher = any_enable_hud && !current_hud_visible;
                self.session = Some(ActiveSession {
                    active_games: matched_names.clone(),
                    previous_ui_mode: current_ui_mode,
                    hud_opened_by_watcher,
                    boost_ran: any_run_boost,
                });
                Some(WatcherTransition::Entered {
                    games: matched_names,
                    enable_hud: any_enable_hud,
                    run_boost: any_run_boost,
                })
            }
            Some(session) => {
                if matched_names.is_empty() {
                    let prev = self.session.take()?;
                    return Some(WatcherTransition::Exited {
                        restore_ui_mode: prev.previous_ui_mode,
                        hide_hud: prev.hud_opened_by_watcher,
                        restore_power_plan: prev.boost_ran,
                    });
                }

                // Ne réouvre jamais le HUD si l'utilisateur l'a fermé manuellement pour le même jeu :
                // seul un nouveau jeu entrant dans `matched_names` peut déclencher `enable_hud`.
                let need_new_hud = newly_enable_hud && !current_hud_visible;
                if need_new_hud {
                    session.hud_opened_by_watcher = true;
                }
                let need_new_boost = newly_run_boost && !session.boost_ran;
                if need_new_boost {
                    session.boost_ran = true;
                }

                if matched_names != session.active_games || need_new_hud || need_new_boost {
                    session.active_games = matched_names.clone();
                    Some(WatcherTransition::GamesUpdated {
                        games: matched_names,
                        enable_hud: need_new_hud,
                        run_boost: need_new_boost,
                    })
                } else {
                    None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_of(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| normalize_game_exe(n)).collect()
    }

    fn game(exe: &str, enable_hud: bool, run_boost: bool) -> AutoSwitchGame {
        AutoSwitchGame {
            exe: exe.to_string(),
            enable_hud,
            run_boost,
        }
    }

    #[test]
    fn game_start_saves_previous_state_and_triggers_actions() {
        let mut machine = GameWatcherMachine::new();
        let cfg = vec![game("valorant.exe", true, true)];

        // Aucun jeu actif -> aucune transition.
        assert_eq!(
            machine.reconcile(&set_of(&["chrome.exe"]), &cfg, UiMode::Normal, false),
            None
        );
        assert!(!machine.is_active());

        // Démarrage du jeu -> transition Entered.
        let entered = machine.reconcile(
            &set_of(&["chrome.exe", "VALORANT.EXE"]),
            &cfg,
            UiMode::Normal,
            false,
        );
        assert_eq!(
            entered,
            Some(WatcherTransition::Entered {
                games: vec!["valorant.exe".to_string()],
                enable_hud: true,
                run_boost: true,
            })
        );
        assert!(machine.is_active());

        // Tick suivant avec le même jeu -> pas de transition redondante.
        assert_eq!(
            machine.reconcile(&set_of(&["valorant.exe"]), &cfg, UiMode::Gamer, true),
            None
        );
    }

    #[test]
    fn multiple_simultaneous_games_only_restore_when_all_exit() {
        let mut machine = GameWatcherMachine::new();
        let cfg = vec![
            game("valorant.exe", false, false),
            game("cs2.exe", true, true),
        ];

        // Jeu 1 démarre sans HUD ni Boost.
        assert_eq!(
            machine.reconcile(&set_of(&["valorant.exe"]), &cfg, UiMode::Normal, false),
            Some(WatcherTransition::Entered {
                games: vec!["valorant.exe".to_string()],
                enable_hud: false,
                run_boost: false,
            })
        );

        // Jeu 2 démarre en parallèle avec HUD + Boost -> GamesUpdated déclenche HUD & Boost.
        assert_eq!(
            machine.reconcile(
                &set_of(&["valorant.exe", "cs2.exe"]),
                &cfg,
                UiMode::Gamer,
                false,
            ),
            Some(WatcherTransition::GamesUpdated {
                games: vec!["cs2.exe".to_string(), "valorant.exe".to_string()],
                enable_hud: true,
                run_boost: true,
            })
        );

        // Jeu 1 se ferme, Jeu 2 tourne toujours -> PAS de restauration.
        assert_eq!(
            machine.reconcile(&set_of(&["cs2.exe"]), &cfg, UiMode::Gamer, true),
            Some(WatcherTransition::GamesUpdated {
                games: vec!["cs2.exe".to_string()],
                enable_hud: false,
                run_boost: false,
            })
        );
        assert!(machine.is_active());

        // Jeu 2 se ferme -> tous les jeux sont fermés, restauration complète.
        assert_eq!(
            machine.reconcile(&set_of(&["explorer.exe"]), &cfg, UiMode::Gamer, true),
            Some(WatcherTransition::Exited {
                restore_ui_mode: UiMode::Normal,
                hide_hud: true,
                restore_power_plan: true,
            })
        );
        assert!(!machine.is_active());
    }

    #[test]
    fn exit_keeps_hud_visible_if_already_visible_before_game() {
        let mut machine = GameWatcherMachine::new();
        let cfg = vec![game("eldenring.exe", true, false)];

        // L'utilisateur avait déjà activé le mode Gamer et le HUD manuellement.
        let entered = machine.reconcile(&set_of(&["eldenring.exe"]), &cfg, UiMode::Gamer, true);
        assert!(matches!(entered, Some(WatcherTransition::Entered { .. })));

        // À la sortie : on ne masque pas le HUD qu'on n'a pas ouvert, et on ne restaure pas
        // un plan d'alimentation qu'on n'a pas modifié (`run_boost == false`).
        assert_eq!(
            machine.reconcile(&set_of(&[]), &cfg, UiMode::Gamer, true),
            Some(WatcherTransition::Exited {
                restore_ui_mode: UiMode::Gamer,
                hide_hud: false,
                restore_power_plan: false,
            })
        );
    }

    #[test]
    fn normalizes_exe_paths_case_quotes_and_extension() {
        assert_eq!(normalize_game_exe("VALORANT.EXE"), "valorant");
        assert_eq!(normalize_game_exe("  \"C:\\Riot Games\\Valorant.exe\" "), "valorant");
        assert_eq!(normalize_game_exe("cs2"), "cs2");
        assert_eq!(display_game_exe("  CS2.EXE "), "cs2.exe");

        let mut machine = GameWatcherMachine::new();
        let cfg = vec![
            game("  \"C:\\Games\\Cyberpunk2077.EXE\" ", true, true),
            game("cyberpunk2077", true, false), // doublon normalisé
        ];
        let entered = machine.reconcile(
            &set_of(&["cyberpunk2077.exe"]),
            &cfg,
            UiMode::Normal,
            false,
        );
        assert_eq!(
            entered,
            Some(WatcherTransition::Entered {
                games: vec!["cyberpunk2077.exe".to_string()],
                enable_hud: true,
                run_boost: true,
            })
        );
    }

    #[test]
    fn clearing_config_mid_session_restores_cleanly() {
        let mut machine = GameWatcherMachine::new();
        let cfg = vec![game("apex.exe", true, true)];

        assert!(machine
            .reconcile(&set_of(&["apex.exe"]), &cfg, UiMode::Normal, false)
            .is_some());
        assert_eq!(
            machine.reconcile(&set_of(&["apex.exe"]), &[], UiMode::Gamer, true),
            Some(WatcherTransition::Exited {
                restore_ui_mode: UiMode::Normal,
                hide_hud: true,
                restore_power_plan: true,
            })
        );
    }

    #[test]
    fn does_not_reopen_hud_if_user_closes_it_mid_game() {
        let mut machine = GameWatcherMachine::new();
        let cfg = vec![game("valorant.exe", true, false)];

        assert_eq!(
            machine.reconcile(&set_of(&["valorant.exe"]), &cfg, UiMode::Normal, false),
            Some(WatcherTransition::Entered {
                games: vec!["valorant.exe".to_string()],
                enable_hud: true,
                run_boost: false,
            })
        );

        // L'utilisateur masque le HUD manuellement (`current_hud_visible = false`) pendant la partie :
        // le watcher ne doit PAS le rouvrir de force au tick suivant.
        assert_eq!(
            machine.reconcile(&set_of(&["valorant.exe"]), &cfg, UiMode::Gamer, false),
            None
        );
    }

    #[test]
    fn manual_ui_mode_change_mid_game_is_respected_on_exit() {
        let mut machine = GameWatcherMachine::new();
        let cfg = vec![game("cs2.exe", false, false)];

        assert!(machine
            .reconcile(&set_of(&["cs2.exe"]), &cfg, UiMode::Normal, false)
            .is_some());

        // L'utilisateur choisit manuellement de rester en mode Gamer pendant la partie.
        machine.notify_manual_mode_change(UiMode::Gamer);

        assert_eq!(
            machine.reconcile(&set_of(&[]), &cfg, UiMode::Gamer, false),
            Some(WatcherTransition::Exited {
                restore_ui_mode: UiMode::Gamer,
                hide_hud: false,
                restore_power_plan: false,
            })
        );
    }
}
