import { connect } from 'react-redux'
import actions from '../store/actionCreaters'
import store from '../store/store'
import { imagineAPI } from '../../bridge/web'
import { isTaskSavable } from '../../common/task'
import __ from '../../locales'
import {
  ITaskItem,
  IOptimizeOptions,
  IState,
  SaveType,
  SupportedExt,
  TaskStatus,
} from '../../common/types'
import * as apis from '../apis'
import TaskView, { ITaskProps, ITaskDispatchProps, ITaskOwnProps } from '../components/TaskView'

export default connect<ITaskProps, ITaskDispatchProps, ITaskOwnProps, IState>(
  (state, ownProps) => ({
    task: state.tasks[ownProps.index],
  }),
  (dispatch) => ({
    onContextMenu(task: ITaskItem) {
      const { id } = task
      const currentTask = () => store.getState().tasks.find((item) => item.id === id)
      imagineAPI?.showContextMenu?.([
        {
          id: 'task-preview',
          text: __('preview_image'),
          enabled: task.status !== TaskStatus.FAIL,
          action() {
            const current = currentTask()
            if (current && current.status !== TaskStatus.FAIL) dispatch(actions.taskDetail(id))
          },
        },
        {
          id: 'task-save-as',
          text: __('save_as'),
          enabled: isTaskSavable(task),
          action() {
            const current = currentTask()
            if (current && isTaskSavable(current)) apis.fileSave([current.optimized], SaveType.SAVE_AS)
          },
        },
        {
          id: 'task-remove',
          text: __('remove_from_list'),
          action() { dispatch(actions.taskDelete([id])) },
        },
      ]).catch((error) => imagineAPI.logger.error(error))
    },
    onRemove(task: ITaskItem) {
      dispatch(actions.taskDelete([task.id]))
    },
    onOptionsChange(id: string, options: IOptimizeOptions) {
      dispatch(actions.taskUpdateOptions(id, options))
    },
    onExportChange(id: string, ext: SupportedExt, firstFrameOnly?: boolean) {
      dispatch(actions.taskUpdateExport(id, ext, firstFrameOnly))
    },
    onClick(task: ITaskItem) {
      dispatch(actions.taskDetail(task.id))
    },
    onSave(task: ITaskItem, type: SaveType) {
      if (task.optimized) {
        apis.fileSave([task.optimized], type)
      }
    },
  }),
)(TaskView)
