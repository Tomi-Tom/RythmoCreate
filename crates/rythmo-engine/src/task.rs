//! Suivi d'une tâche longue : progression et annulation, communs à toutes les étapes.

use std::fmt;

/// Erreur signalant que l'utilisateur a annulé la tâche.
#[derive(Debug, Clone, Copy)]
pub struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("annulé")
    }
}

impl std::error::Error for Cancelled {}

/// Vrai si l'erreur provient d'une annulation.
pub fn is_cancelled(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Cancelled>().is_some()
}

/// Évènement de progression transmis à l'appelant.
#[derive(Debug, Clone)]
pub struct Progress {
    /// Libellé lisible de l'étape en cours.
    pub label: String,
    /// Avancée dans [0, 1] si elle est connue.
    pub fraction: Option<f32>,
}

/// Contexte d'exécution passé aux étapes : remonte la progression, porte l'annulation.
pub struct Task<'a> {
    report: Box<dyn FnMut(&Progress) -> bool + 'a>,
    cancelled: bool,
}

impl<'a> Task<'a> {
    /// `report` renvoie `false` pour demander l'annulation.
    pub fn new(report: impl FnMut(&Progress) -> bool + 'a) -> Self {
        Task { report: Box::new(report), cancelled: false }
    }

    /// Tâche sans suivi (tests, appels internes).
    pub fn silent() -> Task<'static> {
        Task::new(|_| true)
    }

    /// Signale l'étape en cours ; renvoie `Err(Cancelled)` si l'annulation est demandée.
    pub fn step(&mut self, label: impl Into<String>, fraction: Option<f32>) -> anyhow::Result<()> {
        if self.cancelled {
            return Err(Cancelled.into());
        }
        let p = Progress { label: label.into(), fraction: fraction.map(|f| f.clamp(0.0, 1.0)) };
        if !(self.report)(&p) {
            self.cancelled = true;
            return Err(Cancelled.into());
        }
        Ok(())
    }

    /// Variante pour une boucle : `i` éléments traités sur `n`.
    pub fn count(&mut self, label: &str, i: usize, n: usize) -> anyhow::Result<()> {
        self.step(format!("{label} ({:.0} %)", i as f32 * 100.0 / n.max(1) as f32), Some(i as f32 / n.max(1) as f32))
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_propagates() {
        let mut calls = 0;
        let mut t = Task::new(|_| {
            calls += 1;
            calls < 2
        });
        assert!(t.step("a", None).is_ok());
        let e = t.step("b", Some(0.5)).unwrap_err();
        assert!(is_cancelled(&e));
        assert!(t.step("c", None).is_err());
    }
}
