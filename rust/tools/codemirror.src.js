// ui/vendor/codemirror.js bundan üretilir. Yenilemek için boş bir klasörde:
//   npm i @codemirror/state @codemirror/view @codemirror/commands @codemirror/language @codemirror/search @codemirror/legacy-modes @lezer/highlight esbuild
//   npx esbuild codemirror.src.js --bundle --minify --format=esm --target=es2022 --legal-comments=none --outfile=codemirror.js
export { EditorSelection, EditorState, StateEffect, StateField } from '@codemirror/state';
export { EditorView, Decoration, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection } from '@codemirror/view';
export { defaultKeymap, history, historyKeymap, indentLess } from '@codemirror/commands';
export { StreamLanguage, HighlightStyle, syntaxHighlighting, indentUnit } from '@codemirror/language';
export { search, SearchQuery, setSearchQuery, findNext, findPrevious, openSearchPanel, closeSearchPanel } from '@codemirror/search';
export { yaml } from '@codemirror/legacy-modes/mode/yaml';
export { toml } from '@codemirror/legacy-modes/mode/toml';
export { properties } from '@codemirror/legacy-modes/mode/properties';
export { json } from '@codemirror/legacy-modes/mode/javascript';
export { tags } from '@lezer/highlight';
