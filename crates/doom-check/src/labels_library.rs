//! The labels of dates and uploads (SPEC.md sections 14.9 and 14.10).

use super::{Analysis, Label, REQUEST, U};
use doom_code::calendar::Form;
use doom_code::{served, Builtin, Cap};
use doom_syntax::Expr;

impl<'a> Analysis<'a, '_> {
    /// The form of a date stands in the source, so that what it shows is known.
    pub(super) fn form(&mut self, b: Builtin, form: Option<&Expr>, line: u32) {
        if b != Builtin::TimeFormat {
            return;
        }
        match form.and_then(Expr::plain).map(Form::new) {
            None => self.report.error(line, "B020", "time.format() requires a literal form of the date"),
            Some(Err(why)) => self.report.error(line, "B021", format!("time.format(): {why}")),
            Some(Ok(_)) => {}
        }
    }

    /// Whatever is known of a file from a visitor is what a field of the form would be.
    pub(super) fn upload(
        &mut self,
        b: Builtin,
        args: &'a [Expr],
        (file, other): (Label, Label),
        line: u32,
    ) -> Label {
        match b {
            Builtin::UploadText => {
                self.decides(file, line);
                file
            }
            Builtin::UploadSave => {
                self.no_secret(file | other, b, line);
                if let Some(path) = args.get(1) {
                    self.path(b, path, other, line);
                    self.kept(path, line);
                }
                U
            }
            Builtin::UploadSample => {
                let module = self.scope.modules.get(self.module);
                if !module.is_some_and(|m| m.name.ends_with("_test")) {
                    let msg =
                        "upload.sample() is there for tests only, in files named *_test.doom; visitors \
                               send files to a route that says 'upload'";
                    self.report.error(line, "B003", msg);
                }
                self.decides(file | other, line);
                file | other | U | REQUEST
            }
            _ => file,
        }
    }

    /// Refuses a name under which `upload.save` could store nothing.
    fn kept(&mut self, path: &Expr, line: u32) {
        let whole = |name: &str| served::keeps(name).is_some();
        let ending = |ending: &str| served::found_as(ending).is_some();
        if !self.ends_well(path, Cap::FsWrite, whole, ending) {
            let msg = "upload.save() stores nothing under this name: the ending has to say what the first bytes \
                       of the file say, as upload.kind() gives it, and no page, script, svg or text can be told \
                       that way; take the text of a file with upload.text()";
            self.report.error(line, "B021", msg);
        }
    }
}
