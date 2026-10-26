import { createSignal, createUniqueId, For, onMount, Show } from 'solid-js';
import * as api from '../../features/templates/application';
import type { CustomTemplate } from '../../features/templates/application';
import { ModalLayer } from '../common/ModalLayer';
import './TemplateManager.css';
import type { OperationLeaseRegistry } from '../../workflows/operationLease';

type Confirmation = { target: CustomTemplate; source?: CustomTemplate; content?: string; delete?: boolean };

// Every confirmation captures the revisions actually shown to the user.
export function TemplateManager(props: { selectionContent?: string; onClose?: () => void; onPending?: (pending: boolean) => void; leaseRegistry?: OperationLeaseRegistry }) {
  const id = createUniqueId();
  const [templates, setTemplates] = createSignal<CustomTemplate[]>([]);
  const [selected, setSelected] = createSignal<CustomTemplate>();
  const [name, setName] = createSignal('');
  const [content, setContent] = createSignal(props.selectionContent ?? '');
  const [pending, setPending] = createSignal(false);
  const [error, setError] = createSignal('');
  const [notice, setNotice] = createSignal('');
  const [confirmation, setConfirmation] = createSignal<Confirmation>();
  const selectionSave = () => props.selectionContent !== undefined;
  const refresh = async () => { setTemplates(await api.listCustomTemplates()); };
  const run = async (action: () => Promise<void>) => {
    if (pending()) return;
    setPending(true); props.onPending?.(true); setError(''); setNotice('');
    const lease = props.leaseRegistry?.register('Save custom template');
    try { await action(); } catch (cause) { setError(String(cause)); }
    finally { lease?.release(); setPending(false); props.onPending?.(false); }
  };
  onMount(() => void run(refresh));
  const choose = (template?: CustomTemplate) => {
    setSelected(template); setName(template?.name ?? ''); setContent(template?.content ?? '');
    setError(''); setNotice('');
  };
  const success = async () => {
    await refresh();
    if (selectionSave()) props.onClose?.();
    else { choose(); setNotice('Template saved.'); }
  };
  const stale = async () => {
    setConfirmation(undefined);
    await refresh();
    setError('This template changed or was deleted. Review the latest version before trying again. Your draft is kept.');
  };
  const create = () => run(async () => {
    const result = await api.createCustomTemplate(name(), content());
    if (result.kind === 'conflict') setConfirmation({ target: result.existing, content: content() });
    else await success();
  });
  const edit = () => run(async () => {
    const template = selected();
    if (!template) return;
    const result = await api.updateCustomTemplate(template.id, template.revision, content());
    if (result.kind === 'updated') { setSelected(result.template); await refresh(); setNotice('Template saved.'); }
    else await stale();
  });
  const rename = () => run(async () => {
    const template = selected();
    if (!template) return;
    const result = await api.renameCustomTemplate(template.id, template.revision, name());
    if (result.kind === 'conflict') setConfirmation({ source: result.source, target: result.target });
    else if (result.kind === 'renamed') { setSelected(result.template); await refresh(); setNotice('Template renamed.'); }
    else await stale();
  });
  const confirm = () => run(async () => {
    const value = confirmation();
    if (!value) return;
    // Consume the prompt even if the request fails; retries require a fresh review.
    setConfirmation(undefined);
    const result = value.delete
      ? await api.deleteCustomTemplate(value.target.id, value.target.revision, true)
      : value.source
        ? await api.replaceCustomTemplateFromRename(value.source.id, value.source.revision,
          value.target.id, value.target.revision, value.target.name, true)
        : await api.overwriteCustomTemplate(value.target.id, value.target.revision, value.content ?? '', true);
    if (['deleted', 'replaced', 'updated'].includes(result.kind)) await success();
    else await stale();
  });
  return <section class="template-manager" aria-label="Custom templates">
    <p>Global templates, available in every collection. Changes save immediately. Insert with /name or /template:name.</p>
    <Show when={error()}><p role="alert">{error()}</p></Show>
    <Show when={notice()}><p role="status">{notice()}</p></Show>
    <fieldset disabled={pending() || Boolean(confirmation())}>
      <Show when={!selectionSave()}>
        <button type="button" class="btn btn-secondary" onClick={() => choose()}>New template</button>
        <ul class="template-list"><For each={templates()}>{template => <li>
          <button type="button" class="btn btn-text" aria-pressed={selected()?.id === template.id}
            onClick={() => choose(template)}>{template.name}</button>
        </li>}</For></ul>
        <button type="button" class="btn btn-text" onClick={() => void run(refresh)}>Refresh library</button>
      </Show>
      <label for={`${id}-name`}>Template name</label>
      <input id={`${id}-name`} value={name()} onInput={event => setName(event.currentTarget.value)} />
      <Show when={!selectionSave()} fallback={<pre class="template-preview">{props.selectionContent}</pre>}>
        <label for={`${id}-content`}>Template source</label>
        <textarea id={`${id}-content`} value={content()} onInput={event => setContent(event.currentTarget.value)} />
      </Show>
      <div class="template-actions">
        <Show when={selected()} fallback={<button class="btn btn-primary" disabled={!name().trim()}
          onClick={() => void create()}>Save template</button>}>
          <button class="btn btn-primary" onClick={() => void edit()}>Save content</button>
          <button class="btn btn-secondary" disabled={!name().trim()} onClick={() => void rename()}>Rename template</button>
          <button class="btn btn-secondary" onClick={() => setConfirmation({ target: selected()!, delete: true })}>Delete template</button>
        </Show>
      </div>
    </fieldset>
    <Show when={confirmation()}>{value => <ModalLayer isOpen labelledBy={`${id}-confirm`} pending={pending()}
      onClose={() => setConfirmation(undefined)} contentClass="template-dialog">
      <h2 id={`${id}-confirm`}>{value().delete ? 'Delete template permanently?' : 'Replace existing template?'}</h2>
      <p>{value().delete ? `Permanently delete “${value().target.name}”? This cannot be undone.`
        : `Replace “${value().target.name}” with ${value().source ? `“${value().source!.name}” and remove the original` : 'the selected Markdown source'}?`}</p>
      <pre class="template-preview">{value().target.content}</pre>
      <button class="btn btn-secondary" disabled={pending()} onClick={() => setConfirmation(undefined)}>Cancel</button>
      <button class="btn btn-primary" disabled={pending()} onClick={() => void confirm()}>{value().delete ? 'Delete permanently' : 'Confirm replacement'}</button>
    </ModalLayer>}</Show>
  </section>;
}

export function SaveSelectionTemplateDialog(props: { content: string; onClose: () => void }) {
  const id = createUniqueId();
  const [pending, setPending] = createSignal(false);
  return <ModalLayer pending={pending()} isOpen labelledBy={id} onClose={props.onClose} contentClass="template-dialog">
    <h2 id={id}>Save selection as new template</h2>
    <TemplateManager selectionContent={props.content} onClose={props.onClose} onPending={setPending} />
    <button class="btn btn-secondary" disabled={pending()} onClick={props.onClose}>Close</button>
  </ModalLayer>;
}
