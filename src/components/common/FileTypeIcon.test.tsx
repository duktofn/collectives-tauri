import { fireEvent, render, screen } from '@solidjs/testing-library';
import { createSignal } from 'solid-js';
import { describe, expect, it } from 'vitest';
import { FileTypeIcon } from './FileTypeIcon';

describe('file type icons', () => {
  it('updates with the path without changing a file row accessible name or text', async () => {
    render(() => {
      const [path, setPath] = createSignal('note.md');
      return <button onClick={() => setPath('Player.cs')}><FileTypeIcon path={path()} /><span>Example</span></button>;
    });
    const row = screen.getByRole('button', { name: 'Example' });
    expect(row.textContent).toBe('Example');
    const icon = row.querySelector('.file-type-icon')!;
    expect(icon.getAttribute('aria-hidden')).toBe('true'); expect(icon.getAttribute('data-file-icon')).toBe('markdown');
    await fireEvent.click(row);
    expect(icon.getAttribute('data-file-icon')).toBe('c-sharp'); expect(icon.getAttribute('title')).toBe('C#');
    expect(row.textContent).toBe('Example');
    expect(icon.getAttribute('data-icon-set')).toBe('vscode-seti');
    expect((icon as HTMLElement).style.getPropertyValue('--file-icon-size')).toBe('16px');
    expect(icon.querySelector('svg')).toBeNull();
  });
});
