import sourceTheme from '../assets/file-types/vscode-seti.json';
import { fileExtension } from './fileCapabilities.generated';
interface Associations { file: string; fileNames: Record<string, string>; fileExtensions: Record<string, string>; languageIds: Record<string, string> }
interface Definition { fontCharacter: string; fontColor?: string }
const theme = sourceTheme as Associations & { light: Associations; iconDefinitions: Record<string, Definition> };
const types: Record<string, { label: string; language?: string }> = Object.create(null);
function define(extensions: string, label: string, language?: string) {
  for (const extension of extensions.split(' ')) types[extension] = { label, language };
}
define('md markdown', 'Markdown', 'markdown');
define('txt', 'Plain text');
define('cs', 'C#', 'csharp');
define('js mjs cjs', 'JavaScript', 'javascript');
define('jsx', 'JavaScript JSX', 'javascriptreact');
define('ts', 'TypeScript', 'typescript');
define('tsx', 'TypeScript TSX', 'typescriptreact');
define('c', 'C source', 'c');
define('h', 'C header', 'c');
define('cpp cc cxx', 'C++ source', 'cpp');
define('hpp hh hxx', 'C++ header', 'cpp');
define('rs', 'Rust', 'rust');
define('py pyw', 'Python', 'python');
define('java', 'Java', 'java');
define('go', 'Go', 'go');
define('json jsonc', 'JSON', 'json');
define('yaml yml', 'YAML', 'yaml');
define('toml', 'TOML', 'properties');
define('xml', 'XML', 'xml');
define('html htm', 'HTML', 'html');
define('css', 'CSS', 'css');
define('scss', 'SCSS', 'scss');
define('sass', 'Sass', 'sass');
define('less', 'Less', 'less');
define('sh bash zsh', 'Shell script', 'shellscript');
define('ps1 psm1', 'PowerShell', 'powershell');
define('sql', 'SQL', 'sql');
define('ini cfg conf config', 'Configuration', 'properties');
define('log', 'Log');
define('csv tsv', 'Delimited data');
define('png jpg jpeg gif webp bmp ico svg', 'Image');
define('zip rar 7z tar gz', 'Archive');
define('pdf', 'PDF document');
function lookup(values: Record<string, string>, key: string): string | undefined {
  return Object.prototype.hasOwnProperty.call(values, key) ? values[key] : undefined;
}
function resolveIcon(associations: Associations, name: string, language?: string): string | undefined {
  const filename = lookup(associations.fileNames, name);
  if (filename) return filename;
  for (let dot = name.indexOf('.'); dot >= 0; dot = name.indexOf('.', dot + 1)) {
    const icon = lookup(associations.fileExtensions, name.slice(dot + 1));
    if (icon) return icon;
  }
  return language ? lookup(associations.languageIds, language) : undefined;
}
export function fileTypePresentation(path: string) {
  const extension = fileExtension(path);
  const name = path.replace(/\\/g, '/').split('/').pop()?.toLowerCase() ?? '';
  const type = types[extension] ?? { label: extension ? `${extension.toUpperCase()} file` : 'File' };
  const id = resolveIcon(theme, name, type.language) ?? theme.file;
  const lightId = resolveIcon(theme.light, name, type.language) ?? (id === theme.file ? theme.light.file : id);
  const definition = theme.iconDefinitions[id] ?? theme.iconDefinitions[theme.file];
  const light = theme.iconDefinitions[lightId] ?? definition;
  return { label: type.label, icon: id.replace(/^_/, ''), extension,
    character: String.fromCodePoint(parseInt(definition.fontCharacter.slice(1), 16)),
    lightCharacter: String.fromCodePoint(parseInt(light.fontCharacter.slice(1), 16)),
    color: definition.fontColor ?? 'currentColor', lightColor: light.fontColor ?? 'currentColor' };
}
