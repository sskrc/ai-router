import type { TokenRow } from '../../api/types'

/** A size in bytes as the screen writes it: GiB or MiB with one decimal where it helps, KiB under that. */
export const bytesText = (bytes: number): string => {
  const gib = bytes / 1024 ** 3
  if (gib >= 1) return `${gib.toFixed(gib >= 10 ? 0 : 1)} GiB`
  const mib = bytes / 1024 ** 2
  if (mib >= 1) return `${mib.toFixed(mib >= 10 ? 0 : 1)} MiB`
  return `${Math.max(0, Math.round(bytes / 1024))} KiB`
}

/** A span of seconds as `1m 05s`, `2h 03m` or `45s`. */
export const spanText = (seconds: number): string => {
  const whole = Math.max(0, Math.floor(seconds))
  if (whole < 60) return `${whole}s`
  const minutes = Math.floor(whole / 60)
  if (minutes < 60) return `${minutes}m ${String(whole % 60).padStart(2, '0')}s`
  return `${Math.floor(minutes / 60)}h ${String(minutes % 60).padStart(2, '0')}m`
}

/** What a window or a demand names its token by: the token's name, else the id the router gave. */
export const tokenNameOf = (tokens: readonly TokenRow[] | undefined, id: string): string => tokens?.find((token) => token.id === id)?.name ?? id

/** The time of day as the page's language writes it, to the second (`12:34:56`). */
export const timeText = (ms: number, language: string): string => new Date(ms).toLocaleTimeString(language, { hour: '2-digit', minute: '2-digit', second: '2-digit' })

/** A response time: `12 ms`, or `1.2 s` from a second up. */
export const latencyText = (ms: number): string => (ms >= 1000 ? `${(ms / 1000).toFixed(1)} s` : `${Math.round(ms)} ms`)
