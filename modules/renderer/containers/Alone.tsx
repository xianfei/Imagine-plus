import React, { PureComponent } from 'react'
import { connect } from 'react-redux'
import classnames from 'classnames'
import ImageOptions from '../components/ImageOptions'
import ImageViewer from '../components/ImageViewer'
import Modal from '../components/Modal'
import Icon from '../components/Icon'
import SizeReduce from '../components/SizeReduce'
import RadioGroup from '../components/RadioGroup'
import AnimationBadge, { previewUrl } from '../components/AnimationBadge'
import TargetTypeSelect from '../components/TargetTypeSelect'
import actions from '../store/actionCreaters'
import { getActiveTask } from '../store/selectors'
import {
  ITaskItem,
  IOptimizeOptions,
  TaskStatus,
  IImageFile,
  IState,
  SupportedExt,
} from '../../common/types'
import __ from '../../locales'

import './Alone.less'

interface IAloneProps {
  task?: ITaskItem
  hdrPreview: boolean
}

interface IAloneDispatchProps {
  onClose(): void
  onOptionsChange(id: string, options: IOptimizeOptions): void
  onExportChange(id: string, ext: SupportedExt, firstFrameOnly?: boolean): void
  onToggleHdrPreview(enabled: boolean): void
}

const enum ImageStage {
  beforeOptimized = 'before_optimized',
  afterOptimized = 'after_optimized',
  compare = 'compare',
}

const imageStageList = [ImageStage.beforeOptimized, ImageStage.afterOptimized, ImageStage.compare]

interface IAloneState {
  imageStage: ImageStage,
}

class Alone extends PureComponent<IAloneProps & IAloneDispatchProps, IAloneState> {
  constructor(props: IAloneProps & IAloneDispatchProps) {
    super(props)

    this.state = {
      imageStage: ImageStage.afterOptimized,
    }
  }

  componentDidMount() {
    window.addEventListener('keyup', this.handleKeyPress)
  }

  componentWillUnmount() {
    window.removeEventListener('keyup', this.handleKeyPress)
  }

  handleOptionsChange = (options: IOptimizeOptions) => {
    const { onOptionsChange, task } = this.props
    if (task) {
      onOptionsChange(task.id, options)
    }
  }

  handleKeyPress = (e: KeyboardEvent) => {
    const { onClose } = this.props
    if (e.keyCode === 27) {
      onClose()
    }
  }

  handleImageStageChange = (value: ImageStage) => {
    const { task } = this.props

    if (!task) return

    // heic sources become previewable once the backend has decoded the
    // PNG intermediate (image.url is swapped by the reducer); until then
    // ignore the switch instead of showing a broken image
    if (
      (task.image.ext === SupportedExt.heic && task.image.url.endsWith('.heic'))
      || (task.image.ext === SupportedExt.pdf && task.image.url.endsWith('.pdf'))
      || (task.image.ext === SupportedExt.raw && !task.image.url.endsWith('.1.png'))
    ) {
      return
    }
    this.setState({
      imageStage: value,
    })
  }

  handleExtChange = (ext: SupportedExt, firstFrameOnly?: boolean) => {
    const { task, onExportChange } = this.props
    if (task) {
      onExportChange(task.id, ext, firstFrameOnly)
    }
  }

  renderControllers() {
    const { imageStage } = this.state
    const { task, hdrPreview, onToggleHdrPreview } = this.props
    if (!task) return null
    const {
      image, options, status,
    } = task
    const exportExt = options.exportExt || image.ext

    return (
      <div>
        { status === TaskStatus.PROCESSING || status === TaskStatus.PENDING
          ? <Icon className="-spin" name="color" />
          : null}
        <button
          type="button"
          className={classnames('paper hdr-toggle', { '-active': hdrPreview })}
          title={__('hdr_preview_toggle')}
          aria-pressed={hdrPreview}
          onClick={() => onToggleHdrPreview(!hdrPreview)}
        >
          HDR
        </button>
        <SizeReduce task={task} />
        <div className="paper alone-options">
          <TargetTypeSelect
            animated={!!image.posterUrl}
            firstFrameOnly={options.firstFrameOnly}
            sourceExt={image.ext}
            targetExt={exportExt}
            onChange={this.handleExtChange}
          />
          <ImageOptions
            ext={exportExt}
            options={options}
            precision
            onChange={this.handleOptionsChange}
          />
        </div>
        <RadioGroup
          className="original-check -standard"
          data={imageStageList}
          value={imageStage}
          renderItem={__}
          onChange={this.handleImageStageChange}
        />
      </div>
    )
  }

  render() {
    const { task, onClose } = this.props
    const { imageStage } = this.state

    /**
     * image that show in imageViewew
     */
    let image: IImageFile | undefined
    if (task) {
      image = imageStage === ImageStage.afterOptimized
        ? task.optimized
        : task.image
    }

    return (
      <Modal className="alone-modal" visible={!!task} onClose={onClose}>
        <ImageViewer
          src={previewUrl(image, task?.previewPaused)}
          beforeSrc={previewUrl(task?.image, task?.previewPaused)}
          afterSrc={previewUrl(task?.optimized, task?.previewPaused)}
          compareMode={imageStage === ImageStage.compare}
        />
        {
          task && <AnimationBadge task={task} playable={!!image?.posterUrl} />
        }
        {
          task && this.renderControllers()
        }
      </Modal>
    )
  }
}

export default connect<IAloneProps, IAloneDispatchProps, Record<string, never>, IState>((state) => ({
  task: getActiveTask(state),
  hdrPreview: state.globals.outputPreferences.hdrPreview ?? true,
}), (dispatch) => ({
  onClose() {
    dispatch(actions.taskDetail(null))
  },
  onOptionsChange(id: string, options: IOptimizeOptions) {
    dispatch(actions.taskUpdateOptions(id, options))
  },
  onExportChange(id: string, ext: SupportedExt, firstFrameOnly?: boolean) {
    dispatch(actions.taskUpdateExport(id, ext, firstFrameOnly))
  },
  onToggleHdrPreview(enabled: boolean) {
    dispatch(actions.outputPreferences({ hdrPreview: enabled }))
  },
}))(Alone)
