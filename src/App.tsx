import { Component, lazy, Suspense, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { AppProvider, useApp, useDelayed, useEvent } from "./lib/store";
import { api } from "./lib/api";
import { go, PAGE_NAMES, PAGES, useRoute, type Page } from "./lib/route";
import { ripple } from "./lib/water";
import { Button, Problem } from "./ui/controls";
import { Nav } from "./ui/Nav";
import { Toaster } from "./ui/Toaster";
import { Water } from "./ui/Water";
import { Home } from "./pages/Home";
import { Insights } from "./pages/Insights";
import { Dictionary } from "./pages/Dictionary";
import { Snippets } from "./pages/Snippets";
import { Styles } from "./pages/Styles";
import { Notes } from "./pages/Notes";
import { SettingsPage } from "./pages/Settings";
import { Onboarding } from "./onboarding/Onboarding";

const BarPreview = lazy(() => import("./ui/BarPreview"));

const VIEWS: Record<Page, () => ReactNode> = {
  home: Home,
  insights: Insights,
  dictionary: Dictionary,
  snippets: Snippets,
  styles: Styles,
  notes: Notes,
  settings: SettingsPage,
};

export function App() {
  return (
    <Catch>
      <AppProvider waiting={(boot, retry) => <Waiting message={boot.state === "failed" ? boot.message : null} retry={retry} />}>
        <Window />
      </AppProvider>
      <Toaster />
      {api.backend === "mock" && window.parent === window && (
        <Suspense>
          <BarPreview />
        </Suspense>
      )}
    </Catch>
  );
}

function Waiting({ message, retry }: { message: string | null; retry: () => void }) {
  const slow = useDelayed(!message, 600);
  if (message) {
    return (
      <main className="page">
        <Problem title="Uttered could not start" message={message} onRetry={retry} />
      </main>
    );
  }
  return (
    <p className="page starting" role="status">
      {slow ? "Starting…" : ""}
    </p>
  );
}

function Window() {
  const { settings, session } = useApp();
  const { page } = useRoute();
  const [onboarding, setOnboarding] = useState(!settings.onboarded);

  // "Set up again" in Settings turns this back on.
  useEffect(() => {
    if (!settings.onboarded) setOnboarding(true);
  }, [settings.onboarded]);

  useEvent("navigate", ({ page: target }) => go(target));

  // The water answers: a drop on the pink side while you talk, one on the blue side when it is written.
  useEffect(() => {
    if (session.kind === "listening") {
      ripple("said");
      const timer = setInterval(() => ripple("said"), 1700);
      return () => clearInterval(timer);
    }
    if (session.kind === "inserted" || session.kind === "copied") ripple("written");
  }, [session.kind]);

  useEffect(() => {
    const keys = (ev: KeyboardEvent) => {
      const mod = ev.ctrlKey || ev.metaKey;
      if (!mod || ev.altKey || ev.shiftKey || onboarding) return;
      const index = Number(ev.key) - 1;
      const target = PAGES[index];
      if (target) go(target);
      else if (ev.key === ",") go("settings");
      else if (ev.key === "f") {
        const search = document.querySelector<HTMLInputElement>("[data-search]");
        if (!search) return;
        search.focus();
        search.select();
      } else return;
      ev.preventDefault();
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [onboarding]);

  const View = VIEWS[page];
  return (
    <>
      <Water deep={onboarding || page === "home"} />
      {onboarding ? (
        <Onboarding
          onDone={() => {
            setOnboarding(false);
            go("home");
          }}
        />
      ) : (
        <>
          <a
            className="skip"
            href="#main"
            onClick={(ev) => {
              ev.preventDefault();
              document.getElementById("main")?.focus();
            }}
          >
            Skip to the page
          </a>
          <Nav page={page} />
          <Main key={page} page={page}>
            <Catch>
              <View />
            </Catch>
          </Main>
        </>
      )}
    </>
  );
}

let firstPage = true;

function Main({ page, children }: { page: Page; children: ReactNode }) {
  const ref = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    document.title = page === "home" ? "Uttered" : `${PAGE_NAMES[page]}, Uttered`;
    if (firstPage) {
      firstPage = false;
      return;
    }
    window.scrollTo(0, 0);
    // A new page starts at its top for a keyboard or screen reader too.
    ref.current?.focus({ preventScroll: true });
  }, [page]);
  return (
    <main id="main" className="page" data-page={page} tabIndex={-1} ref={ref} aria-label={PAGE_NAMES[page]}>
      {children}
    </main>
  );
}

/** One broken part must never leave a blank window. */
class Catch extends Component<{ children: ReactNode }, { broken: boolean }> {
  state = { broken: false };
  static getDerivedStateFromError() {
    return { broken: true };
  }
  componentDidCatch(error: unknown) {
    console.error("This part of the window stopped", error);
  }
  render() {
    if (!this.state.broken) return this.props.children;
    return (
      <div className="problem" role="alert">
        <h2>This page stopped working</h2>
        <p>Dictation is not affected. Your words are safe.</p>
        <Button onClick={() => this.setState({ broken: false })}>Open it again</Button>
      </div>
    );
  }
}
