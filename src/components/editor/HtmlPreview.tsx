import { For } from "solid-js";

export interface HtmlPreviewProps {
  content: string;
  fileName: string;
  renderKey?: string | number;
}

/**
 * Renders standalone HTML documents inside a strictly sandboxed iframe.
 * `sandbox=""` blocks script execution, popups, top navigation, and parent/Tauri access
 * while preserving native HTML5/CSS3/SVG rendering fidelity.
 */
export function HtmlPreview(props: HtmlPreviewProps) {
  return (
    <div class="editor-html-preview" data-testid="html-preview">
      <For each={[props.renderKey ?? 0]}>
        {() => (
          <iframe
            class="editor-html-preview-frame"
            title={`${props.fileName} — HTML preview`}
            aria-label={`${props.fileName} — HTML preview`}
            sandbox=""
            referrerpolicy="no-referrer"
            srcdoc={props.content}
          />
        )}
      </For>
    </div>
  );
}
