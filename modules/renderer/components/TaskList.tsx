import React, { useCallback } from 'react'
import { useMeasure } from 'react-use'
import { FixedSizeGrid, GridChildComponentProps, GridItemKeySelector } from 'react-window'
import {
  ITaskItem,
} from '../../common/types'
import { fileSelect, folderSelect } from '../apis'
import Item from '../containers/Task'
import __ from '../../locales'

import './TaskList.less'

export interface ITaskListProps {
  tasks: ITaskItem[]
}

const LIST_MARGIN = 10

export default function TaskList({
  tasks,
}: ITaskListProps) {
  const [ref, { width, height }] = useMeasure<HTMLDivElement>()
  const columnWidth = 260
  const rowHeight = columnWidth + 60
  const columnCount = Math.max(1, Math.floor((width - LIST_MARGIN * 2) / columnWidth))
  const rowCount = Math.ceil(tasks.length / columnCount)
  const taskCount = tasks.length

  const getItemIndex = useCallback((rowIndex: number, columnIndex: number) => rowIndex * columnCount + columnIndex, [columnCount])

  const gridItemKeySelector: GridItemKeySelector = ({ rowIndex, columnIndex }) => {
    const index = getItemIndex(rowIndex, columnIndex)
    return tasks[index]?.id
  }

  const renderItem = useCallback(({ rowIndex, columnIndex, style }: GridChildComponentProps) => {
    const index = getItemIndex(rowIndex, columnIndex)
    if (index >= taskCount) return null

    return (
      <div
        style={style}
      >
        <Item
          index={index}
        />
      </div>
    )
  }, [getItemIndex, taskCount])

  return (
    <div
      ref={ref}
      className="task-list-container"
    >
      {
        tasks.length ? (
          <FixedSizeGrid
            className="task-list"
            style={{ overflowX: 'hidden' }}
            columnWidth={columnWidth}
            columnCount={columnCount}
            rowHeight={rowHeight}
            rowCount={rowCount}
            width={width}
            height={height}
            itemKey={gridItemKeySelector}
          >
            {renderItem}
          </FixedSizeGrid>
        ) : (
          <div className="task-list task-empty">
            <span className="drop-panel">
              <span className="drop-logo" aria-hidden="true">
                <svg className="drop-symbol" viewBox="0 0 48 48">
                  <path d="M9 29 6 15Q5 11 9 10L32 5Q36 4 37 9" />
                  <rect x="12" y="14" width="31" height="26" rx="5" />
                  <circle cx="33" cy="22" r="3" />
                  <path d="M12 33 20 25Q22 23 24 25L37 39M30 31 34 28Q36 26 38 28L43 33" />
                </svg>
              </span>
              <span>{__('drag_files')}</span>
              <small>
                PNG · JPEG · WebP · GIF · AVIF · HEIC · BMP · PDF
                {navigator.platform.startsWith('Mac') && ' · RAW'}
              </small>
              <span className="drop-actions">
                <button type="button" onClick={fileSelect}>{__('choose_images')}</button>
                <button type="button" onClick={folderSelect}>{__('add_folder')}</button>
              </span>
            </span>
          </div>
        )
      }
    </div>
  )
}
