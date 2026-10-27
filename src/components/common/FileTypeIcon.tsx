import { createMemo } from 'solid-js';
import { fileTypePresentation } from '../../shared/fileTypePresentation';
import './FileTypeIcon.css';

/** VS Code's bundled Seti glyphs; filenames retain their accessible name. */
export function FileTypeIcon(props: { path: string; size?: number; class?: string }) {
  const type = createMemo(() => fileTypePresentation(props.path));
  return <span class={`file-type-icon ${props.class ?? ''}`} aria-hidden="true" title={type().label}
    data-icon-set="vscode-seti" data-file-type={type().label} data-file-icon={type().icon} data-file-extension={type().extension}
    style={{ '--file-icon-size': `${props.size ?? 12}px`, '--file-icon-glyph': `"${type().character}"`,
      '--file-icon-glyph-light': `"${type().lightCharacter}"`, '--file-icon-color': type().color, '--file-icon-color-light': type().lightColor }} />;
}
