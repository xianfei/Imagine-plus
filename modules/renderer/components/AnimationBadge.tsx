import React from 'react'
import { useDispatch } from 'react-redux'
import { IImageFile, ITaskItem, supportsAnimation } from '../../common/types'
import actions from '../store/actionCreaters'
import __ from '../../locales'
import './AnimationBadge.less'

export const previewUrl = (image?: IImageFile, paused?: boolean) => (
  paused && image?.posterUrl ? image.posterUrl : image?.previewUrl ?? image?.url
)

export default function AnimationBadge({ task, playable }: { task: ITaskItem, playable: boolean }) {
  const dispatch = useDispatch()
  if (!task.image.posterUrl) return null

  const { options, previewPaused } = task
  const still = options.firstFrameOnly || !supportsAnimation(options.exportExt ?? task.image.ext)
  return (
    <div className="animation-badge">
      {playable && (
        <button
          type="button"
          aria-pressed={!!previewPaused}
          title={__(previewPaused ? 'play_preview' : 'stop_preview')}
          aria-label={__(previewPaused ? 'play_preview' : 'stop_preview')}
          onClick={(event) => {
            event.stopPropagation()
            dispatch(actions.togglePreview(task.id))
          }}
        >
          <span aria-hidden="true">{previewPaused ? '▶' : 'Ⅱ'}</span>
          {__('animated_image')}
        </button>
      )}
      {still && <span className="still-notice">{__('static_output_notice')}</span>}
    </div>
  )
}
