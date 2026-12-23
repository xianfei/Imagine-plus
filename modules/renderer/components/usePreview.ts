import { useEffect, useState } from 'react'
import { IImageFile, IOptimizeOptions, SupportedExt } from '../../common/types'
import { imagineAPI } from '../../bridge/web'

const pending = new Map<string, Promise<string>>()

// Cards are virtualized. Skip requests for cells that disappear during fast
// scrolling, and never install an old image after a task or PDF page changes.
export default function usePreview(
  image: IImageFile | undefined,
  options: IOptimizeOptions | undefined,
  paused: boolean | undefined,
  thumbnail: boolean,
) {
  const [loaded, setLoaded] = useState<{ key: string, url: string | null }>()
  const fallback = paused && image?.posterUrl ? image.posterUrl : image?.previewUrl ?? image?.url
  const needsDecode = image && [SupportedExt.pdf, SupportedExt.heic, SupportedExt.raw].includes(image.ext)
  const request = image && !image.posterUrl && !image.previewUrl && imagineAPI?.preview
    && (needsDecode || (thumbnail && image.size > 512 * 1024))
  const pdfOptions = image?.ext === SupportedExt.pdf
    ? JSON.stringify([options?.pdfDpi, options?.pdfWhiteBg, options?.resize])
    : ''
  const key = request ? JSON.stringify([image.id, image.ext, thumbnail, pdfOptions]) : ''

  useEffect(() => {
    if (!key || !image || !options || loaded?.key === key) return undefined
    let cancelled = false
    const timer = window.setTimeout(() => {
      if (!imagineAPI?.preview) return
      let work = pending.get(key)
      if (!work) {
        work = imagineAPI.preview({ image, options }, thumbnail).finally(() => pending.delete(key))
        pending.set(key, work)
      }
      work.then((url) => {
        if (!cancelled) setLoaded({ key, url })
      }).catch(() => {
        // A PDF or RAW source cannot be displayed directly by an img tag.
        // null is a terminal failure, undefined means still waiting.
        const unsupported = image.ext === SupportedExt.pdf || image.ext === SupportedExt.raw
        if (!cancelled) setLoaded({ key, url: unsupported ? null : fallback || null })
      })
    }, thumbnail ? 75 : 0)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [image, options, key, thumbnail, fallback, loaded])

  if (!key) return fallback
  return loaded?.key === key ? loaded.url : undefined
}
