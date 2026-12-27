// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::app::document::PageMeta;
use proa_core::{
    ClassList, ComponentRole, DataLoader, RenderOutcome, StaticRaw, WebContext, WebRenderSync,
    WriteBuf, WriteError,
};
use proa_framework_axum::Outlet;
use proa_macros::{html, html_sync};

use super::data::EcosystemFilter;
use crate::components::icons::SearchIcon;

pub(super) struct Directory<C = Outlet> {
    pub class: Option<&'static str>,
    pub children: C,
}

impl<C> Directory<C> {
    pub const fn new(children: C) -> Self {
        Self {
            class: None,
            children,
        }
    }
}

impl<C: proa_core::WebRender> proa_core::WebRender for Directory<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        let class = ClassList::<2>::new()
            .add("ecosystem-page")
            .add_opt(self.class);
        html! {
            <div data-ecosystem-page class={class}>{self.children}</div>
            <script>{StaticRaw(ECOSYSTEM_SCRIPT)}</script>
        }
        .render(cx)
    }
}

#[derive(Clone, Copy)]
pub(super) struct EcosystemPage<C> {
    pub meta: PageMeta,
    pub section: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub content: C,
}

impl<L, B, C> WebRenderSync<L, B> for EcosystemPage<C>
where
    L: DataLoader,
    B: WriteBuf,
    C: WebRenderSync<L, B>,
{
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext<L, B>) -> impl proa_core::SyncHeadOperation {
        self.meta.apply(cx)
    }

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <header class="ecosystem-intro">
                <div class="site-container">
                    <p class="ecosystem-section-label">"Ecosystem · "{self.section}</p>
                    <h1>{self.title}</h1>
                    <p class="ecosystem-intro-description">{self.description}</p>
                </div>
            </header>
            {self.content}
        }
        .render(cx)
    }
}

pub(super) struct DirectoryControls<'a> {
    pub filters: &'a [EcosystemFilter<'a>],
    pub filter_id: &'static str,
    pub search_id: &'static str,
    pub search_label: &'static str,
    pub count_id: &'static str,
    pub count: usize,
    pub class: Option<&'static str>,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DirectoryControls<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let class = ClassList::<2>::new()
            .add("ecosystem-controls")
            .add_opt(self.class);
        html_sync! {
            <div data-directory-controls class={class}>
                <div
                    id={self.filter_id}
                    class="ecosystem-filters"
                    role="group"
                    aria-label="Filter by category"
                >
                    {for filter in self.filters {
                        html_sync! {
                            <button type="button" data-filter={filter.key} aria-pressed={if filter.key == "all" { "true" } else { "false" }}>
                                {filter.label}
                            </button>
                        }
                    }}
                </div>
                <div class="ecosystem-search">
                    <label>
                        {SearchIcon::new(16)}
                        <input
                            type="search"
                            id={self.search_id}
                            placeholder={self.search_label}
                            aria-label={self.search_label}
                            autocomplete="off"
                        />
                    </label>
                    <span id={self.count_id} role="status">
                        "Showing "
                        {self.count}
                        " of "
                        {self.count}
                    </span>
                </div>
            </div>
        }
        .render(cx)
    }
}

const ECOSYSTEM_SCRIPT: &str = r##"
(function () {
  var bar = document.getElementById("filter-bar");
  var grid = document.getElementById("showcase-grid");
  var search = document.getElementById("ecosystem-app-search") || document.getElementById("ecosystem-tool-search") || document.getElementById("search");
  var count = document.getElementById("count");
  var empty = document.getElementById("empty-state");
  var clear = document.getElementById("clear-search");
  if (!bar || !grid || !search || !count || !empty) return;
  var cards = Array.prototype.slice.call(grid.querySelectorAll(".ecosystem-app-card, .ecosystem-tool-card, .card"));
  var total = cards.length;
  var activeFilter = "all";
  var refresh = function () {
    var q = (search.value || "").trim().toLowerCase();
    var shown = 0;
    cards.forEach(function (card) {
      var matchIndustry = activeFilter === "all" || card.dataset.industry === activeFilter;
      var matchSearch = !q || card.textContent.toLowerCase().indexOf(q) !== -1;
      var show = matchIndustry && matchSearch;
      card.style.display = show ? "" : "none";
      if (show) shown += 1;
    });
    count.textContent = "Showing " + shown + " of " + total;
    empty.classList.toggle("hidden", shown !== 0);
  };
  bar.querySelectorAll("button").forEach(function (button) {
    button.addEventListener("click", function () {
      activeFilter = button.dataset.filter || "all";
      bar.querySelectorAll("button").forEach(function (candidate) {
        candidate.setAttribute("aria-pressed", String(candidate === button));
      });
      refresh();
    });
  });
  search.addEventListener("input", refresh);
  if (clear) {
    clear.addEventListener("click", function () {
      activeFilter = "all";
      bar.querySelectorAll("button").forEach(function (button) {
        button.setAttribute("aria-pressed", String(button.dataset.filter === "all"));
      });
      search.value = "";
      refresh();
      search.focus();
    });
  }
  refresh();
})();

(function () {
  var bar = document.getElementById("registry-filter-bar");
  var list = document.getElementById("registry-list");
  var search = document.getElementById("registry-search");
  var count = document.getElementById("registry-count");
  var empty = document.getElementById("registry-empty-state");
  var clear = document.getElementById("registry-clear-search");
  if (!bar || !list || !search || !count || !empty) return;
  var items = Array.prototype.slice.call(list.querySelectorAll(".registry-request"));
  var total = items.length;
  var activeFilter = "all";
  var refresh = function () {
    var q = (search.value || "").trim().toLowerCase();
    var shown = 0;
    items.forEach(function (item) {
      var matchCat = activeFilter === "all" || item.dataset.cat === activeFilter || (activeFilter === "claimed" && item.hasAttribute("data-claimed"));
      var matchSearch = !q || item.textContent.toLowerCase().indexOf(q) !== -1;
      var show = matchCat && matchSearch;
      item.style.display = show ? "" : "none";
      if (show) shown += 1;
    });
    count.textContent = "Showing " + shown + " of " + total;
    empty.classList.toggle("hidden", shown !== 0);
  };
  bar.querySelectorAll("button").forEach(function (button) {
    button.addEventListener("click", function () {
      activeFilter = button.dataset.filter || "all";
      bar.querySelectorAll("button").forEach(function (candidate) {
        candidate.setAttribute("aria-pressed", String(candidate === button));
      });
      refresh();
    });
  });
  search.addEventListener("input", refresh);
  if (clear) {
    clear.addEventListener("click", function () {
      activeFilter = "all";
      bar.querySelectorAll("button").forEach(function (button) {
        button.setAttribute("aria-pressed", String(button.dataset.filter === "all"));
      });
      search.value = "";
      refresh();
      search.focus();
    });
  }
  list.querySelectorAll(".registry-vote").forEach(function (button) {
    var number = button.querySelector(".registry-vote-count");
    if (!number) return;
    var base = parseInt(number.textContent || "0", 10);
    var voted = false;
    button.addEventListener("click", function (event) {
      event.preventDefault();
      voted = !voted;
      number.textContent = String(base + (voted ? 1 : 0));
      button.setAttribute("aria-pressed", String(voted));
    });
  });
  refresh();
})();
"##;
