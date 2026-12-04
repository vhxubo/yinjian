/**
 * 伪装文案映射。
 *
 * 真实文本始终保存在 textarea 中；此模块只生成「等长、等宽」的展示文本。
 * 按 UTF-16 单元 1:1 映射，宽字符用中文源、窄字符用 ASCII 源，
 * 因此两层在等宽字体下逐字对齐，光标/选区不会漂移。
 */

export interface MimicPreset {
  id: string
  label: string
  template: string
}

export const DEFAULT_MIMIC_TEMPLATE =
  '2026-12-03 09:14:22 INFO  [system] heartbeat ok, cache warmed, 0 pending tasks. ' +
  '2026-12-03 09:15:07 DEBUG [sync] local index rebuilt in 42ms, 128 entries scanned. ' +
  '系统心跳正常，缓存已预热，无待处理任务。' +
  '2026-12-03 09:18:02 WARN  [storage] disk usage 61%, cleanup scheduled for 03:00. ' +
  '2026-12-03 09:20:44 INFO  [auth] session refreshed, token expires in 3600s. ' +
  '配置已加载，端口映射正常，服务运行中。'

export const MIMIC_PRESETS: MimicPreset[] = [
  { id: 'log', label: '系统日志', template: DEFAULT_MIMIC_TEMPLATE },
  {
    id: 'config',
    label: '配置文件',
    template:
      '[server] host = 127.0.0.1 port = 8080 tls = false workers = 4 ' +
      '[database] pool_size = 16 timeout = 3000 auto_migrate = true ' +
      '服务配置已读取，连接池正常，监听端口已就绪。' +
      'debug = false log_level = info cache_ttl = 600 registry = local',
  },
  {
    id: 'article',
    label: '文章段落',
    template:
      '清晨的阳光穿过窗棂，落在安静的桌面上。城市尚未完全醒来，远处只有零星的车声。' +
      '他翻开笔记本，把昨夜的想法重新整理一遍。那些零散的句子逐渐连成清晰的脉络。' +
      'Everything starts with a small note, quietly written and carefully kept.',
  },
]

/** 判断一个 UTF-16 单元是否为全角/宽字符 */
function isWideUnit(unit: string): boolean {
  const code = unit.charCodeAt(0)
  return (
    (code >= 0x1100 && code <= 0x115f) ||
    (code >= 0x2e80 && code <= 0xa4cf) ||
    (code >= 0xac00 && code <= 0xd7a3) ||
    (code >= 0xf900 && code <= 0xfaff) ||
    (code >= 0xfe10 && code <= 0xfe19) ||
    (code >= 0xfe30 && code <= 0xfe6f) ||
    (code >= 0xff00 && code <= 0xff60) ||
    (code >= 0xffe0 && code <= 0xffe6)
  )
}

function isSurrogate(unit: string): boolean {
  const code = unit.charCodeAt(0)
  return code >= 0xd800 && code <= 0xdfff
}

/** 从模板中提取指定宽度类型的可用字符单元 */
function unitsFor(template: string, wide: boolean): string[] {
  const source = template.replace(/[\r\n\t]+/g, ' ')
  const units: string[] = []
  for (let i = 0; i < source.length; i++) {
    const unit = source[i]
    if (isSurrogate(unit)) continue
    if (isWideUnit(unit) === wide) units.push(unit)
  }
  return units
}

/**
 * 按真实文本长度循环截取模板，生成等长展示文本。
 * 真实文本里的换行保留在相同位置，以维持视觉行数一致。
 */
export function buildMimicText(real: string, template: string, offset = 0): string {
  const length = real.length
  if (length === 0) return ''

  const source = template.trim().length > 0 ? template : DEFAULT_MIMIC_TEMPLATE
  const narrow = unitsFor(source, false)
  const wide = unitsFor(source, true)
  const narrowUnits = narrow.length > 0 ? narrow : ['x']
  const wideUnits = wide.length > 0 ? wide : ['记']

  const start = Math.trunc(Number.isFinite(offset) ? offset : 0)
  const narrowStart = ((start % narrowUnits.length) + narrowUnits.length) % narrowUnits.length
  const wideStart = ((start % wideUnits.length) + wideUnits.length) % wideUnits.length

  let narrowIndex = 0
  let wideIndex = 0
  let out = ''

  for (let i = 0; i < length; i++) {
    const unit = real[i]
    if (unit === '\n' || unit === '\r') {
      out += '\n'
    } else if (isWideUnit(unit)) {
      out += wideUnits[(wideStart + wideIndex++) % wideUnits.length]
    } else {
      // emoji 等代理项对按两个窄单元处理，仍占两个等宽字符位
      out += narrowUnits[(narrowStart + narrowIndex++) % narrowUnits.length]
    }
  }

  return out
}

/** 供状态栏显示的字符数（按 Unicode 码点计数） */
export function countChars(text: string): number {
  return Array.from(text).length
}
