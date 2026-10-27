/* @refresh reload */
import { render } from "solid-js/web";

const fixtureEnabled = import.meta.env.VITE_PHASE4_VISUAL_FIXTURE === "1";
const phase5FixtureEnabled = import.meta.env.VITE_PHASE5_WORKFLOW_FIXTURE === "1";
if (new URLSearchParams(location.search).get('surface') === 'quick-notes') {
  void import('./components/quickNotes/QuickNotesCompanion').then(({ QuickNotesCompanion }) => render(() => <QuickNotesCompanion />, document.getElementById('root') as HTMLElement));
} else if (phase5FixtureEnabled) {
  void import("./visual-fixtures/phase5WorkflowFixture").then(({ Phase5WorkflowFixture }) => render(() => <Phase5WorkflowFixture />, document.getElementById("root") as HTMLElement));
} else if (fixtureEnabled) {
  void import("./visual-fixtures/phase4ShellFixture").then(({ Phase4ShellFixture }) => render(() => <Phase4ShellFixture />, document.getElementById("root") as HTMLElement));
} else {
  void import("./App").then(({ default: App }) => render(() => <App />, document.getElementById("root") as HTMLElement));
}
