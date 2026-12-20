/* @refresh reload */
import { render } from "solid-js/web";
import { applyCachedStartupTheme, markStartupOrigin } from "./lib/startupThemeCache";

markStartupOrigin();
applyCachedStartupTheme();

const root = document.getElementById("root") as HTMLElement;
const mount = (component: () => import("solid-js").JSX.Element) => {
  root.replaceChildren();
  render(component, root);
};

const fixtureEnabled = import.meta.env.VITE_PHASE4_VISUAL_FIXTURE === "1";
const phase5FixtureEnabled = import.meta.env.VITE_PHASE5_WORKFLOW_FIXTURE === "1";
if (new URLSearchParams(location.search).get('surface') === 'quick-notes') {
  root.replaceChildren();
  void import('./components/quickNotes/QuickNotesCompanion').then(({ QuickNotesCompanion }) => mount(() => <QuickNotesCompanion />));
} else if (phase5FixtureEnabled) {
  void import("./visual-fixtures/phase5WorkflowFixture").then(({ Phase5WorkflowFixture }) => mount(() => <Phase5WorkflowFixture />));
} else if (fixtureEnabled) {
  void import("./visual-fixtures/phase4ShellFixture").then(({ Phase4ShellFixture }) => mount(() => <Phase4ShellFixture />));
} else {
  void import("./App").then(({ default: App }) => mount(() => <App />));
}
