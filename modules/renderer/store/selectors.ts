import { createSelector } from 'reselect'
import { isTaskSavable } from '../../common/task'
import { IState, TaskStatus } from '../../common/types'

export const getTasks = (state: IState) => state.tasks
export const getActiveId = (state: IState) => state.globals.activeId

export const getActiveTask = createSelector(
  getTasks,
  getActiveId,
  (tasks, id) => tasks.find((task) => task.id === id),
)

export const getUnsavedTaskCount = createSelector(
  getTasks,
  (tasks) => tasks.filter((task) => (
    task.status === TaskStatus.DONE && !task.saved
  )).length,
)

export const getOutputTotal = createSelector(getTasks, (tasks) => {
  let count = 0
  let originalBytes = 0
  let outputBytes = 0
  for (const task of tasks) {
    if (isTaskSavable(task)) {
      count += 1
      originalBytes += task.image.size
      outputBytes += task.optimized.size
    }
  }
  return {
    count,
    originalBytes,
    outputBytes,
    total: tasks.length,
  }
})
