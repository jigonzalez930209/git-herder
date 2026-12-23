//! Operation labels as shown to the user. The labels themselves stay in English: they are
//! stored in the journal, identify tasks and appear in logs.

/// English beginning of a label and its translation, longest first where they overlap.
const ES: &[(&str, &str)] = &[
    ("Stage all", "Preparar todo"),
    ("Stage lines in", "Preparar líneas de"),
    ("Stage ", "Preparar "),
    ("Unstage all", "Quitar todo de preparados"),
    ("Unstage lines in", "Quitar de preparados líneas de"),
    ("Unstage ", "Quitar de preparados "),
    ("Discard lines in", "Descartar líneas de"),
    ("Discard ", "Descartar "),
    ("Ignore ", "Ignorar "),
    ("Amend commit", "Enmendar el commit"),
    ("Checkout ", "Cambiar a "),
    ("Create branch", "Crear la rama"),
    ("Rename remote", "Renombrar el remoto"),
    ("Rename ", "Renombrar "),
    ("Delete branch", "Eliminar la rama"),
    ("Delete tag", "Eliminar la etiqueta"),
    ("Delete ", "Eliminar "),
    ("Merge ", "Fusionar "),
    ("Interactive rebase onto", "Rebase interactivo sobre"),
    ("Rebase onto", "Rebase sobre"),
    ("Revert ", "Revertir "),
    ("Accept Ours for", "Usar el nuestro en"),
    ("Accept Theirs for", "Usar el suyo en"),
    ("Resolve ", "Resolver "),
    ("Tag ", "Etiquetar "),
    ("Note removed from", "Nota eliminada de"),
    ("Note on", "Nota en"),
    ("Stash changes", "Guardar cambios en stash"),
    ("Pop stash", "Recuperar stash"),
    ("Apply stash", "Aplicar stash"),
    ("Drop stash", "Eliminar stash"),
    (
        "Fetch & update all branches",
        "Fetch y actualizar todas las ramas",
    ),
    ("Force push (with lease)", "Push forzado (con lease)"),
    ("Add remote", "Añadir el remoto"),
    ("Remove remote", "Quitar el remoto"),
    ("Set URL of", "Cambiar la URL de"),
    ("Prune worktrees", "Limpiar worktrees"),
    ("Prune ", "Limpiar "),
    ("Start bisect", "Iniciar bisect"),
    ("Reset bisect", "Terminar bisect"),
    ("Reset ", "Reset "),
    ("Add worktree", "Añadir el worktree"),
    ("Remove worktree", "Quitar el worktree"),
    ("Update submodules", "Actualizar submódulos"),
    ("Sync submodules", "Sincronizar submódulos"),
    ("Continue ", "Continuar "),
    ("Skip ", "Saltar "),
    ("Abort ", "Abortar "),
    ("Undo", "Deshacer"),
];

/// Names of the operations in progress inside a label ("Continue rebasing").
const ES_PROGRESS: &[(&str, &str)] = &[
    ("cherry-picking", "cherry-pick"),
    ("merging", "fusión"),
    ("rebasing", "rebase"),
    ("reverting", "revert"),
    ("bisecting", "bisect"),
];

/// An operation in progress, as a badge ("MERGING").
pub fn progress_text(op: git_core::InProgressOp) -> String {
    let label = op.label();
    let es = ES_PROGRESS
        .iter()
        .find(|(en, _)| crate::i18n::language() == "es" && label.eq_ignore_ascii_case(en));
    es.map_or_else(|| label.to_owned(), |(_, es)| es.to_uppercase())
}

/// `label` in the current language.
pub fn label_text(label: &str) -> String {
    if crate::i18n::language() != "es" {
        return label.to_owned();
    }
    let found = ES
        .iter()
        .find_map(|(en, es)| label.strip_prefix(en).map(|rest| format!("{es}{rest}")));
    match found {
        Some(s) => {
            let s = s
                .replace(" file(s)", " archivo(s)")
                .replace(" files", " archivos");
            match ES_PROGRESS.iter().find(|(en, _)| s.ends_with(en)) {
                Some((en, es)) => format!("{}{es}", s.trim_end_matches(en)),
                None => s,
            }
        }
        None => label.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    /// Every kind of label has a translation (names that stay in English aside).
    #[test]
    fn prefixes_are_reachable() {
        for (i, (en, _)) in super::ES.iter().enumerate() {
            let first = super::ES.iter().position(|(p, _)| en.starts_with(p));
            assert_eq!(first, Some(i), "{en} is hidden by an earlier prefix");
        }
    }
}
