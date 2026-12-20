import { syntaxTree } from '@codemirror/language';
import { RangeSetBuilder, Extension } from '@codemirror/state';
import { Decoration, DecorationSet, EditorView, ViewPlugin, ViewUpdate } from '@codemirror/view';
import { EmptyWidget } from './empty-widget';
import { inlineClasses, inlineFormattingAt } from './inline-formatting';

interface DecSpec {
  from: number;
  to: number;
  value: Decoration;
}

class RenderPlugin {
  decorations: DecorationSet;
  atomic: DecorationSet;

  constructor(view: EditorView) {
    const { decorations, atomic } = this.buildDecorations(view);
    this.decorations = decorations;
    this.atomic = atomic;
  }

  update(update: ViewUpdate) {
    const shouldRebuild =
      update.docChanged ||
      update.selectionSet ||
      update.viewportChanged ||
      syntaxTree(update.startState) !== syntaxTree(update.state) ||
      update.transactions.some((tr) => tr.reconfigured);

    if (shouldRebuild) {
      const { decorations, atomic } = this.buildDecorations(update.view);
      this.decorations = decorations;
      this.atomic = atomic;
    }
  }

  buildDecorations(view: EditorView): { decorations: DecorationSet; atomic: DecorationSet } {
    const decs: DecSpec[] = [];
    const atomicDecs: DecSpec[] = [];
    const tree = syntaxTree(view.state);
    const editable = view.state.facet(EditorView.editable) && !view.state.readOnly;
    const isActive = (from: number, to: number) => editable &&
      view.state.selection.ranges.some((range) => range.empty
        // Keep the closing boundary visible so native input has a real DOM
        // position after the delimiter, including at the end of the document.
        ? range.head > from && range.head <= to
        : range.from < to && range.to > from);

    if (editable) {
      const drafts = new Set<string>();
      for (const range of view.state.selection.ranges) {
        for (const span of inlineFormattingAt(view.state, range.head)) {
          const key = `${span.name}:${span.from}:${span.to}`;
          if (!span.draft || drafts.has(key)) continue;
          drafts.add(key);
          decs.push({ from: span.from, to: span.to, value: Decoration.mark({ class: inlineClasses[span.name] }) });
        }
      }
    }

    const decoratedListLines = new Set<number>();
    const decoratedQuoteLines = new Map<number, number>();
    const isLineActive = (lineFrom: number, lineTo: number) => editable &&
      view.state.selection.ranges.some((range) => range.empty
        ? range.head >= lineFrom && range.head <= lineTo
        : range.from <= lineTo && range.to >= lineFrom);

    for (const { from, to } of view.visibleRanges) {
      tree.iterate({
        from,
        to,
        enter(node) {
          const name = node.name;
          const nodeFrom = node.from;
          const nodeTo = node.to;

          // Headings
          if (name.startsWith('ATXHeading')) {
            const level = parseInt(name.replace('ATXHeading', '')) || 1;
            decs.push({
              from: nodeFrom,
              to: nodeFrom,
              value: Decoration.line({
                class: `cm-heading cm-heading-${level}`,
              }),
            });
          }

          // Heading HeaderMark (e.g. #, ##)
          if (name === 'HeaderMark' && node.node.parent?.name.startsWith('ATXHeading')) {
            const heading = node.node.parent;
            if (editable && view.state.selection.ranges.some(range => range.empty
              ? range.head >= heading.from && range.head <= heading.to
              : range.from < heading.to && range.to > heading.from)) return;
            const line = view.state.doc.lineAt(nodeFrom);
            // Hiding an empty heading removes its entire editable DOM range.
            // Native input then lands before the marker instead of after it.
            if (view.state.facet(EditorView.editable) && /^ {0,3}#{1,6}[\t #]*$/.test(line.text))
              return;
            const lineEnd = line.to;
            const maxTo = Math.min(nodeTo + 1, lineEnd);
            const val = Decoration.replace({
              widget: new EmptyWidget(),
            });
            decs.push({
              from: nodeFrom,
              to: maxTo, // include space after # safely
              value: val,
            });
            atomicDecs.push({
              from: nodeFrom,
              to: maxTo,
              value: val,
            });
          }

          // Keep inline styling while exposing the active span's real delimiters.
          const inlineClass = inlineClasses[name];
          if (inlineClass) {
            decs.push({
              from: nodeFrom,
              to: nodeTo,
              value: Decoration.mark({ class: inlineClass }),
            });

            if (!isActive(nodeFrom, nodeTo)) {
              // Parser marks also cover __bold__, nested emphasis, and multi-backtick code.
              for (let child = node.node.firstChild; child; child = child.nextSibling) {
                if (!['EmphasisMark', 'CodeMark', 'StrikethroughMark'].includes(child.name)) continue;
                const dec = {
                  from: child.from,
                  to: child.to,
                  value: Decoration.replace({ widget: new EmptyWidget() }),
                };
                decs.push(dec);
                atomicDecs.push(dec);
              }
            }
          }

          // Inline Markdown links: render label cleanly when inactive/Read, reveal [label](url) while active in Write.
          if (name === 'Link') {
            let openBracket: { from: number; to: number } | null = null;
            let closeBracket: { from: number; to: number } | null = null;
            let openParen: { from: number; to: number } | null = null;
            let closeParen: { from: number; to: number } | null = null;
            for (let child = node.node.firstChild; child; child = child.nextSibling) {
              if (child.name !== 'LinkMark') continue;
              const mark = view.state.doc.sliceString(child.from, child.to);
              if (mark === '[' && !openBracket) openBracket = { from: child.from, to: child.to };
              else if (mark === ']' && openBracket && !closeBracket) closeBracket = { from: child.from, to: child.to };
              else if (mark === '(' && closeBracket && !openParen) openParen = { from: child.from, to: child.to };
              else if (mark === ')' && openParen) closeParen = { from: child.from, to: child.to };
            }
            if (openBracket && closeBracket && openParen && closeParen && openBracket.to < closeBracket.from) {
              decs.push({
                from: openBracket.to,
                to: closeBracket.from,
                value: Decoration.mark({ class: 'cm-link-text' }),
              });
              if (!isActive(nodeFrom, nodeTo)) {
                const hideOpen = {
                  from: openBracket.from,
                  to: openBracket.to,
                  value: Decoration.replace({ widget: new EmptyWidget() }),
                };
                const hideResource = {
                  from: closeBracket.from,
                  to: nodeTo,
                  value: Decoration.replace({ widget: new EmptyWidget() }),
                };
                decs.push(hideOpen, hideResource);
                atomicDecs.push(hideOpen, hideResource);
              }
            }
          }

          // Blockquotes: apply line styling with nesting depth and hide raw `>` markers unless editing that line
          if (name === 'Blockquote') {
            let depth = 1;
            for (let ancestor = node.node.parent; ancestor; ancestor = ancestor.parent) {
              if (ancestor.name === 'Blockquote') depth += 1;
            }
            const clampedDepth = Math.min(4, depth);
            const lineStart = view.state.doc.lineAt(nodeFrom).number;
            const lineEnd = view.state.doc.lineAt(nodeTo).number;
            for (let i = lineStart; i <= lineEnd; i++) {
              const line = view.state.doc.line(i);
              const prevDepth = decoratedQuoteLines.get(line.from) ?? 0;
              if (clampedDepth > prevDepth) {
                decoratedQuoteLines.set(line.from, clampedDepth);
              }
            }
          }

          if (name === 'QuoteMark') {
            const line = view.state.doc.lineAt(nodeFrom);
            if (!isLineActive(line.from, line.to)) {
              let hideTo = nodeTo;
              if (hideTo < line.to && view.state.doc.sliceString(hideTo, hideTo + 1) === ' ') {
                hideTo += 1;
              }
              const hideDec = {
                from: nodeFrom,
                to: hideTo,
                value: Decoration.replace({ widget: new EmptyWidget() }),
              };
              decs.push(hideDec);
              atomicDecs.push(hideDec);
            }
          }

          // Bullet & ordered list items: visual indentation, nesting progression, and marker breathing room.
          if (name === 'ListMark') {
            let depth = 0;
            let listKind: 'cm-bullet-line' | 'cm-ordered-line' = 'cm-bullet-line';
            for (let ancestor = node.node.parent; ancestor; ancestor = ancestor.parent) {
              if (ancestor.name === 'BulletList' || ancestor.name === 'OrderedList') {
                if (depth === 0) {
                  listKind = ancestor.name === 'OrderedList' ? 'cm-ordered-line' : 'cm-bullet-line';
                }
                depth += 1;
              }
            }
            const clampedDepth = Math.min(6, Math.max(1, depth));
            const line = view.state.doc.lineAt(nodeFrom);
            if (!decoratedListLines.has(line.from)) {
              decoratedListLines.add(line.from);
              decs.push({
                from: line.from,
                to: line.from,
                value: Decoration.line({
                  class: `cm-list-line ${listKind} cm-list-depth-${clampedDepth}`,
                }),
              });
            }
            decs.push({
              from: nodeFrom,
              to: nodeTo,
              value: Decoration.mark({
                class: 'cm-list-mark',
              }),
            });
          }

          // Horizontal Rule
          if (name === 'HorizontalRule') {
            // Empty **|** / __|__ pairs parse as rules, but must remain editable.
            if (isActive(nodeFrom, nodeTo) && /^([*_])(?:[\t ]*\1){3,}[\t ]*$/.test(view.state.doc.sliceString(nodeFrom, nodeTo))) {
              decs.push({ from: nodeFrom, to: nodeTo, value: Decoration.mark({ class: 'cm-strong' }) });
              return;
            }
            decs.push({
              from: nodeFrom,
              to: nodeTo,
              value: Decoration.mark({
                class: 'cm-hr',
              }),
            });
          }
        },
      });
    }

    for (const [lineFrom, depth] of decoratedQuoteLines) {
      const depthClass = depth > 1 ? ` cm-blockquote-depth-${depth}` : '';
      decs.push({
        from: lineFrom,
        to: lineFrom,
        value: Decoration.line({
          class: `cm-blockquote-line${depthClass}`,
        }),
      });
    }

    // Sort decorations: by 'from' ascending, then by 'startSide' ascending, then by 'to' descending
    decs.sort((a, b) => {
      if (a.from !== b.from) return a.from - b.from;
      if (a.value.startSide !== b.value.startSide) {
        return a.value.startSide - b.value.startSide;
      }
      return b.to - a.to;
    });

    atomicDecs.sort((a, b) => {
      if (a.from !== b.from) return a.from - b.from;
      if (a.value.startSide !== b.value.startSide) {
        return a.value.startSide - b.value.startSide;
      }
      return b.to - a.to;
    });

    const builder = new RangeSetBuilder<Decoration>();
    const atomicBuilder = new RangeSetBuilder<Decoration>();
    let lastFrom = -1;
    let lastTo = -1;

    for (const dec of decs) {
      if (dec.from >= lastFrom) {
        const isReplacement = dec.value.spec.widget !== undefined;
        if (isReplacement && dec.from < lastTo) {
          continue;
        }

        builder.add(dec.from, dec.to, dec.value);
        if (isReplacement) {
          lastTo = dec.to;
        }
        lastFrom = dec.from;
      }
    }

    lastFrom = -1;
    lastTo = -1;
    for (const dec of atomicDecs) {
      if (dec.from >= lastFrom) {
        const isReplacement = dec.value.spec.widget !== undefined;
        if (isReplacement && dec.from < lastTo) {
          continue;
        }

        if (isReplacement) {
          atomicBuilder.add(dec.from, dec.to, dec.value);
          lastTo = dec.to;
        }
        lastFrom = dec.from;
      }
    }

    return {
      decorations: builder.finish(),
      atomic: atomicBuilder.finish(),
    };
  }
}

const renderPlugin = ViewPlugin.fromClass(RenderPlugin, {
  decorations: (v) => v.decorations,
});

export const renderDecorationsExtension: Extension = [
  renderPlugin,
  EditorView.atomicRanges.of((view) => {
    const plugin = view.plugin(renderPlugin);
    return plugin ? plugin.atomic : Decoration.none;
  }),
];
