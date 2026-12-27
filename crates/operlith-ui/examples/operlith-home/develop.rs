//! Develop 使用固定的合成仓库。目录只筛选文件，不访问磁盘或执行 Git。

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Scope {
    #[default]
    Root,
    Src,
    Migrations,
    Tests,
}

impl Scope {
    pub(super) const ALL: [Self; 4] = [Self::Root, Self::Src, Self::Migrations, Self::Tests];

    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Root => "atlas-service",
            Self::Src => "src",
            Self::Migrations => "migrations",
            Self::Tests => "tests",
        }
    }

    fn contains(self, file: File) -> bool {
        match self {
            Self::Root => true,
            Self::Src => file.path().starts_with("src/"),
            Self::Migrations => file.path().starts_with("migrations/"),
            Self::Tests => file.path().starts_with("tests/"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum File {
    Service,
    Config,
    Tests,
    Preview,
}

impl File {
    pub(super) const ALL: [Self; 4] = [Self::Service, Self::Config, Self::Tests, Self::Preview];

    pub(super) const fn path(self) -> &'static str {
        match self {
            Self::Service => "src/service.rs",
            Self::Config => "src/config.rs",
            Self::Tests => "tests/service_tests.rs",
            Self::Preview => "src/preview.rs",
        }
    }

    pub(super) const fn status(self) -> &'static str {
        if matches!(self, Self::Preview) {
            "Untracked"
        } else {
            "Modified"
        }
    }

    pub(super) const fn marker(self) -> &'static str {
        if matches!(self, Self::Preview) {
            "?"
        } else {
            "M"
        }
    }

    pub(super) const fn counts(self) -> (usize, usize) {
        match self {
            Self::Service => (9, 1),
            Self::Config => (4, 2),
            Self::Tests => (6, 0),
            Self::Preview => (12, 0),
        }
    }
}

/// 空目录保留上次文件身份；回到可见目录时恢复选择。
#[derive(Default)]
pub(super) struct DevelopState {
    pub(super) scope: Scope,
    selected: Option<File>,
    pub(super) wrap: bool,
    pub(super) reviewed: Option<File>,
}

impl DevelopState {
    pub(super) fn files(&self) -> impl Iterator<Item = File> + '_ {
        File::ALL
            .into_iter()
            .filter(|file| self.scope.contains(*file))
    }

    pub(super) fn selected(&self) -> Option<File> {
        self.selected
            .filter(|file| self.scope.contains(*file))
            .or_else(|| self.files().next())
    }

    pub(super) fn select_scope(&mut self, scope: Scope) {
        self.scope = scope;
        if let Some(file) = self.selected() {
            self.selected = Some(file);
        }
        self.reviewed = None;
    }

    pub(super) fn select_file(&mut self, file: File) {
        if self.scope.contains(file) && self.selected() != Some(file) {
            self.selected = Some(file);
            self.reviewed = None;
        }
    }

    pub(super) fn review(&mut self) {
        self.reviewed = self.selected();
    }
}

/// 原型中的差异样例。其他文件共用原型的简短演示内容。
pub(super) fn diff(file: File) -> &'static [(u16, &'static str, &'static str)] {
    if file == File::Service {
        &[
            (18, " ", "impl Service {"),
            (
                19,
                " ",
                "  pub async fn handle(&self, req: Request) -> Result<Response> {",
            ),
            (20, " ", "    let ctx = self.context();"),
            (21, "-", "    let result = process(req, ctx).await;"),
            (
                21,
                "+",
                "    let result = self.process_request(req, ctx).await?;",
            ),
            (22, "+", "    if result.needs_preview() {"),
            (23, "+", "      return Ok(self.preview(result).await);"),
            (24, "+", "    }"),
            (25, " ", "    Ok(result)"),
            (26, " ", "  }"),
            (
                39,
                "+",
                "  async fn process_request(&self, req: Request, ctx: Context)",
            ),
            (40, "+", "    -> Result<Response> {"),
            (41, "+", "    process(req, ctx).await"),
            (42, "+", "  }"),
            (43, "+", "  fn preview(&self, res: Response) -> Response {"),
            (44, " ", "    Response::preview(res)"),
            (45, " ", "  }"),
        ]
    } else {
        &[
            (1, " ", "// Synthetic demonstration"),
            (2, "+", "fn preview_resource() {"),
            (3, "+", "  // Inspect only. No mutation."),
            (4, " ", "}"),
        ]
    }
}
