//! Tâches de fond génériques : n'importe quelle opération du moteur, avec progression et annulation.

use rythmo_core::Project;
use rythmo_engine::{is_cancelled, Task};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Résultat d'une tâche terminée.
pub enum JobOutput {
    /// Un projet (résultat d'analyse ou projet modifié).
    Project(Project),
    /// Un fichier produit ou téléchargé.
    File(PathBuf),
    /// Rien à rapporter (export, téléchargement de modèles…).
    Done,
}

#[derive(Default)]
struct Status {
    label: String,
    fraction: Option<f32>,
    result: Option<Result<JobOutput, JobError>>,
}

pub enum JobError {
    Cancelled,
    Failed(String),
}

/// Tâche en cours d'exécution dans un fil séparé. `K` décrit à l'application ce qu'elle doit
/// faire du résultat.
pub struct Job<K> {
    pub title: String,
    pub kind: K,
    pub started: Instant,
    status: Arc<Mutex<Status>>,
    cancel: Arc<AtomicBool>,
}

impl<K> Job<K> {
    pub fn spawn(title: impl Into<String>, kind: K, work: impl FnOnce(&mut Task) -> anyhow::Result<JobOutput> + Send + 'static) -> Job<K> {
        let status = Arc::new(Mutex::new(Status { label: "Démarrage…".into(), ..Default::default() }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (st, cc) = (status.clone(), cancel.clone());
        std::thread::spawn(move || {
            let st2 = st.clone();
            let mut task = Task::new(move |p| {
                let mut s = st2.lock().unwrap();
                s.label = p.label.clone();
                s.fraction = p.fraction;
                !cc.load(Ordering::Relaxed)
            });
            let res = work(&mut task).map_err(|e| if is_cancelled(&e) { JobError::Cancelled } else { JobError::Failed(format!("{e:#}")) });
            st.lock().unwrap().result = Some(res);
        });
        Job { title: title.into(), kind, started: Instant::now(), status, cancel }
    }

    /// Libellé et avancée courants.
    pub fn progress(&self) -> (String, Option<f32>) {
        let s = self.status.lock().unwrap();
        (s.label.clone(), s.fraction)
    }

    /// Résultat si la tâche est terminée (consommé une seule fois).
    pub fn take_result(&self) -> Option<Result<JobOutput, JobError>> {
        self.status.lock().unwrap().result.take()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
