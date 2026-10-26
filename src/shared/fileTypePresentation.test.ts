import { describe, expect, it } from 'vitest';
import { FILE_CAPABILITIES } from './fileCapabilities.generated';
import { fileTypePresentation } from './fileTypePresentation';

describe('file type presentation', () => {
  it('recognizes every declared file extension with a the VS Code Seti glyph associations', () => {
    for (const capability of FILE_CAPABILITIES) for (const extension of capability.extensions) {
      const type = fileTypePresentation(`D:\\Notes\\Example.${extension.toUpperCase()}`);
      expect(type.extension).toBe(extension); expect(type.character.codePointAt(0)).toBeGreaterThanOrEqual(0xe000);
      expect(type.label).not.toBe(`${extension.toUpperCase()} file`);
    }
  });
  it('distinguishes common languages, data and Markdown files', () => {
    expect(['note.md', 'Player.cs', 'app.js', 'app.ts', 'config.json', 'main.py'].map(file => fileTypePresentation(file).icon))
      .toEqual(['markdown', 'c-sharp', 'javascript', 'typescript', 'json', 'python']);
    expect(fileTypePresentation('note.markdown')).toMatchObject({ label: 'Markdown', icon: 'markdown' });
  });
  it('uses a generic safe fallback for unknown names, extensions and object-property names', () => {
    expect(fileTypePresentation('README').label).toBe('File');
    expect(fileTypePresentation('README.md').icon).toBe('info');
    expect(fileTypePresentation('asset.custom').icon).toBe('default');
    expect(fileTypePresentation('asset.constructor').label).toBe('CONSTRUCTOR file');
    expect(fileTypePresentation('asset.__proto__').icon).toBe('default');
  });
});
