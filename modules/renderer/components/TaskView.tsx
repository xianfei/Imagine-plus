import React, { PureComponent, MouseEvent } from 'react'
import classnames from 'classnames'
import Popper from './Popper'
import Icon from './Icon'
import ImageOptions from './ImageOptions'
import SizeReduce from './SizeReduce'
import AnimationBadge from './AnimationBadge'
import usePreview from './usePreview'
import TargetTypeSelect from './TargetTypeSelect'
import {
  ITaskItem,
  TaskStatus,
  IOptimizeOptions,
  SaveType,
  SupportedExt,
  Empty,
} from '../../common/types'
import * as _ from '../../common/utils'
import __ from '../../locales'
import { isTaskSavable } from '../../common/task'

import './TaskView.less'

export interface ITaskProps {
  task: ITaskItem
}

export interface ITaskOwnProps {
  index: number
}

export interface ITaskDispatchProps {
  onRemove(task: ITaskItem): void
  onContextMenu(task: ITaskItem): void
  onClick(task: ITaskItem): void
  onSave(task: ITaskItem, type: SaveType): void
  onOptionsChange(id: string, options: IOptimizeOptions): void
  onExportChange(id: string, ext: SupportedExt, firstFrameOnly?: boolean): void
}

function Thumbnail({ task }: ITaskProps) {
  const src = usePreview(task.optimized || task.image, task.options, task.previewPaused, true)
  return src ? <img src={src} loading="lazy" decoding="async" alt="" /> : null
}

class TaskView extends PureComponent<ITaskProps & ITaskDispatchProps, Empty> {
  handleContextMenu = (e: MouseEvent<HTMLDivElement>) => {
    const { target } = e
    if (target instanceof Element && target.closest('button, input, textarea, select, [contenteditable]')) return
    e.preventDefault()
    this.props.onContextMenu(this.props.task)
  }

  handleClear = (e: MouseEvent<HTMLElement>) => {
    this.stopEvent(e)

    const { task, onRemove } = this.props
    onRemove(task)
  }

  handleClick = () => {
    const { task, onClick } = this.props

    if (task.status === 'FAIL') return

    onClick(task)
  }

  handleOptionsChange = (options: IOptimizeOptions) => {
    const { task, onOptionsChange } = this.props

    onOptionsChange(task.id, options)
  }

  handleExtChange = (ext: SupportedExt, firstFrameOnly?: boolean) => {
    const { task, onExportChange } = this.props
    onExportChange(task.id, ext, firstFrameOnly)
  }

  handleSave = (e: MouseEvent<Element>, type: SaveType) => {
    this.stopEvent(e)

    const { task, onSave } = this.props
    onSave(task, type)
  }

  handleRefreah = (e: MouseEvent<Element>) => {
    this.stopEvent(e)

    const { task, onOptionsChange } = this.props
    onOptionsChange(task.id, task.options)
  }

  stopEvent = (e: MouseEvent<Element>) => {
    e.preventDefault()
    e.stopPropagation()
  }

  render() {
    const { task } = this.props
    const { image, options } = task
    const destImage = task.optimized || task.image
    const isProcessing = task.status === TaskStatus.PROCESSING
    const exportExt = options.exportExt || image.ext
    const percent = task.status === TaskStatus.DONE && task.optimized && image.size > 0
      ? _.percent((image.size - task.optimized.size) / image.size)
      : null
    const showPercent = percent !== null

    return (
      <div className={classnames('task-view', `-${task.status}`)} onContextMenu={this.handleContextMenu}>
        <div className="image-view" onClick={this.handleClick}>
          <Thumbnail task={task} />
          <AnimationBadge task={task} playable={!!destImage.posterUrl} />
          {options.resize?.enabled && (
            <span className="resize-tag">RESIZED</span>
          )}
          <div className="image-view-menu">
            <Popper
              hoverMode
              popper={<div className="popper-body">{task.status}</div>}
            >
              <span
                className={classnames('traffic', {
                  '-has-percent': showPercent,
                  '-decreased': showPercent && percent > 0,
                  '-increased': showPercent && percent <= 0,
                  '-saved': task.saved,
                })}
              >
                <Icon
                  name={isProcessing ? 'color' : 'dot'}
                  className={classnames('traffic-icon', {
                    '-spin': isProcessing,
                  })}
                />
                {showPercent && (
                  <span className="traffic-percent">
                    {task.saved && <Icon name="success" className="traffic-saved-icon" />}
                    {percent >= 0 ? '-' : '+'}
                    {Math.abs(percent)}
                    %
                  </span>
                )}
              </span>
            </Popper>

            {
              task.status === TaskStatus.FAIL ? (
                <button type="button" className="task-refresh-btn" onClick={this.handleRefreah}>
                  <Icon name="refresh" />
                </button>
              ) : null
            }

            <Popper
              hoverMode
              popper={(
                <div className="popper-menu">
                  <button
                    type="button"
                    disabled={!isTaskSavable(task)}
                    onClick={(e) => this.handleSave(e, SaveType.OVER)}
                  >
                    {__('save')}
                  </button>
                  <button
                    type="button"
                    disabled={!isTaskSavable(task)}
                    onClick={(e) => this.handleSave(e, SaveType.SAVE_AS)}
                  >
                    {__('save_as')}
                  </button>
                </div>
              )}
            >
              <button
                type="button"
                className="task-save-btn"
                disabled={!isTaskSavable(task)}
                onClick={this.stopEvent}
              >
                <Icon name="down" />
              </button>
            </Popper>

            <span className="blank" />

            <button type="button" className="close" onClick={this.handleClear}>
              <Icon name="clear" />
            </button>
          </div>
        </div>
        <div className="image-profile">
          <ImageOptions
            ext={exportExt}
            options={options}
            precision={false}
            onChange={this.handleOptionsChange}
          />
          <div>
            <div className="image-sizes">
              <TargetTypeSelect
                animated={!!image.posterUrl}
                firstFrameOnly={options.firstFrameOnly}
                sourceExt={image.ext}
                targetExt={exportExt}
                onChange={this.handleExtChange}
              />
              <SizeReduce task={task} />
            </div>
          </div>
        </div>
      </div>
    )
  }
}

export default TaskView
