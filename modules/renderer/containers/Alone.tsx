import React, { PureComponent } from 'react'
import { connect } from 'react-redux'
import classnames from 'classnames'
import ImageOptions from '../components/ImageOptions'
import ImageViewer, {
  VIEWER_MATERIALS, ZOOM_MAX, ZOOM_MIN,
} from '../components/ImageViewer'
import Modal from '../components/Modal'
import Icon from '../components/Icon'
import SizeReduce from '../components/SizeReduce'
import RadioGroup from '../components/RadioGroup'
import AnimationBadge from '../components/AnimationBadge'
import usePreview from '../components/usePreview'
import TargetTypeSelect from '../components/TargetTypeSelect'
import actions from '../store/actionCreaters'
import { getActiveTask } from '../store/selectors'
import * as apis from '../apis'
import { isTaskSavable } from '../../common/task'
import {
  ITaskItem,
  IOptimizeOptions,
  TaskStatus,
  IImageFile,
  IState,
  SaveType,
  SupportedExt,
} from '../../common/types'
import __ from '../../locales'

import './Alone.less'

interface IAloneProps {
  task?: ITaskItem
  hdrPreview: boolean
  optionsVisible: boolean
}

interface IAloneDispatchProps {
  onClose(): void
  onOpenSettings(): void
  onSave(image: IImageFile, type: SaveType): void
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
  imageStage: ImageStage
  material: string
  zoom: number
  naturalWidth: number
  naturalHeight: number
  saveMenuOpen: boolean
}

const getFileName = (originalName: string) => originalName.split(/[/\\]/).pop() || originalName

const renderMaterialItem = (material: string) => (
  <div className={classnames('material-cube', `-${material}`)} />
)

interface IComparisonProps {
  task?: ITaskItem
  stage: ImageStage
  material: string
  viewerRef: React.RefObject<ImageViewer>
  onZoomChange(zoom: number): void
  onImageDimensions(width: number, height: number): void
}

function Comparison({
  task,
  stage,
  material,
  viewerRef,
  onZoomChange,
  onImageDimensions,
}: IComparisonProps) {
  const before = usePreview(
    stage === ImageStage.afterOptimized ? undefined : task?.image,
    task?.options,
    task?.previewPaused,
    false,
  )
  const after = usePreview(
    stage === ImageStage.beforeOptimized ? undefined : task?.optimized,
    task?.options,
    task?.previewPaused,
    false,
  )
  const needsResult = stage !== ImageStage.beforeOptimized
  const needsSource = stage !== ImageStage.afterOptimized
  let loading: string | undefined
  let error: string | undefined
  if (task) {
    if (needsResult && task.status === TaskStatus.FAIL) {
      error = __('optimization_failed')
    } else if (needsResult && task.status === TaskStatus.PENDING) {
      loading = __('optimization_pending')
    } else if (needsResult && task.status === TaskStatus.PROCESSING) {
      loading = __('optimization_running')
    } else if ((needsResult && (!task.optimized || after === null)) || (needsSource && before === null)) {
      error = __('preview_failed')
    } else if ((needsResult && !after) || (needsSource && !before)) {
      loading = __('preview_loading')
    }
  }
  return (
    <ImageViewer
      key={task?.id}
      ref={viewerRef}
      src={(needsSource ? before : after) ?? undefined}
      beforeSrc={before ?? undefined}
      afterSrc={after ?? undefined}
      compareMode={stage === ImageStage.compare}
      loading={loading}
      error={error}
      material={material}
      hideMaterialList
      hideZoomControl
      onZoomChange={onZoomChange}
      onImageDimensions={onImageDimensions}
    />
  )
}

class Alone extends PureComponent<IAloneProps & IAloneDispatchProps, IAloneState> {
  viewerRef = React.createRef<ImageViewer>()

  constructor(props: IAloneProps & IAloneDispatchProps) {
    super(props)

    this.state = {
      imageStage: ImageStage.afterOptimized,
      material: VIEWER_MATERIALS[0],
      zoom: 1,
      naturalWidth: 0,
      naturalHeight: 0,
      saveMenuOpen: false,
    }
  }

  componentDidMount() {
    window.addEventListener('keyup', this.handleKeyPress)
    document.addEventListener('mousedown', this.handleClickOutside)
  }

  componentDidUpdate(prevProps: IAloneProps & IAloneDispatchProps) {
    if (prevProps.task?.id !== this.props.task?.id) {
      this.setState({
        zoom: 1,
        naturalWidth: 0,
        naturalHeight: 0,
        saveMenuOpen: false,
      })
    }
  }

  componentWillUnmount() {
    window.removeEventListener('keyup', this.handleKeyPress)
    document.removeEventListener('mousedown', this.handleClickOutside)
  }

  handleClickOutside = (event: MouseEvent) => {
    if (!this.state.saveMenuOpen) return
    const target = event.target as HTMLElement | null
    if (!target?.closest('.alone-save-wrap')) {
      this.setState({ saveMenuOpen: false })
    }
  }

  handleOptionsChange = (options: IOptimizeOptions) => {
    const { onOptionsChange, task } = this.props
    if (task) {
      onOptionsChange(task.id, options)
    }
  }

  handleKeyPress = (e: KeyboardEvent) => {
    const { onClose, optionsVisible } = this.props
    if (e.keyCode === 27) {
      if (this.state.saveMenuOpen) {
        this.setState({ saveMenuOpen: false })
      } else if (!optionsVisible) {
        onClose()
      }
    }
  }

  handleImageStageChange = (value: ImageStage) => {
    const { task } = this.props

    if (!task) return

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

  handleMaterialChange = (material: string) => {
    this.setState({ material })
  }

  handleZoomChange = (zoom: number) => {
    this.setState({ zoom })
  }

  handleImageDimensions = (naturalWidth: number, naturalHeight: number) => {
    this.setState({ naturalWidth, naturalHeight })
  }

  handleZoomIn = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.viewerRef.current?.zoomIn()
  }

  handleZoomOut = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.viewerRef.current?.zoomOut()
  }

  handleFitToView = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.viewerRef.current?.fitToView()
  }

  handleActualSize = (e: React.MouseEvent<HTMLElement>) => {
    e.stopPropagation()
    this.viewerRef.current?.setActualSize()
  }

  handleToggleSaveMenu = () => {
    this.setState((prev) => ({ saveMenuOpen: !prev.saveMenuOpen }))
  }

  handleSaveAction = (type: SaveType) => {
    const { task, onSave } = this.props
    if (task && isTaskSavable(task)) {
      onSave(task.optimized, type)
    }
    this.setState({ saveMenuOpen: false })
  }

  renderHeader(task: ITaskItem) {
    const { onOpenSettings } = this.props
    const { saveMenuOpen } = this.state
    const savable = isTaskSavable(task)
    const isMac = navigator.platform.startsWith('Mac')
    const fileName = getFileName(task.image.originalName)

    return (
      <header
        data-tauri-drag-region="deep"
        className={classnames('alone-header', { '-mac': isMac })}
        style={{ paddingLeft: isMac ? '126px' : '58px' }}
      >
        <span className="alone-filename" title={task.image.originalName}>
          {fileName}
        </span>

        <div className="alone-header-spacer" />

        <div className="alone-header-actions">
          <div className="alone-save-wrap">
            <button
              type="button"
              className="alone-glass-btn alone-save-btn"
              disabled={!savable}
              title={__('save')}
              aria-haspopup="menu"
              aria-expanded={saveMenuOpen}
              onClick={this.handleToggleSaveMenu}
            >
              <Icon name="save" />
              <Icon name="expand-more" className="modern-chevron" />
            </button>
            {saveMenuOpen && savable && (
              <div className="alone-save-menu" role="menu">
                <button type="button" role="menuitem" onClick={() => this.handleSaveAction(SaveType.OVER)}>
                  {__('save_cover')}
                </button>
                <button type="button" role="menuitem" onClick={() => this.handleSaveAction(SaveType.NEW_NAME)}>
                  {__('save_new')}
                </button>
                <button type="button" role="menuitem" onClick={() => this.handleSaveAction(SaveType.SAVE_AS)}>
                  {__('save_as')}
                </button>
              </div>
            )}
          </div>

          <button
            type="button"
            className="alone-glass-btn alone-settings-btn"
            title={__('settings')}
            onClick={onOpenSettings}
          >
            <Icon name="tune" />
          </button>
        </div>
      </header>
    )
  }

  renderControllers(image?: IImageFile) {
    const {
      imageStage, material, zoom, naturalWidth, naturalHeight,
    } = this.state
    const { task, hdrPreview, onToggleHdrPreview } = this.props
    if (!task) return null
    const {
      image: sourceImage, options, status,
    } = task
    const exportExt = options.exportExt || sourceImage.ext
    const showHdrToggle = Boolean(
      sourceImage.isHdr || sourceImage.ext === SupportedExt.raw || task.optimized?.isHdr,
    )

    return (
      <>
        { status === TaskStatus.PROCESSING || status === TaskStatus.PENDING
          ? <Icon className="-spin" name="color" />
          : null}

        <div className="alone-topbar">
          <div className="alone-topbar-left">
            {naturalWidth > 0 && naturalHeight > 0 && (
              <div className={classnames('alone-resolution', `format-${exportExt}`)}>
                <i className="format-dot" aria-hidden="true" />
                <span>
                  {naturalWidth}
                  {' × '}
                  {naturalHeight}
                </span>
              </div>
            )}
            { showHdrToggle && (
              <button
                type="button"
                className={classnames('paper hdr-toggle', { '-active': hdrPreview })}
                title={__('hdr_preview_toggle')}
                aria-pressed={hdrPreview}
                onClick={() => onToggleHdrPreview(!hdrPreview)}
              >
                HDR
              </button>
            )}
          </div>

          <RadioGroup
            className="original-check -standard"
            data={imageStageList}
            value={imageStage}
            renderItem={__}
            onChange={this.handleImageStageChange}
          />

          <div className="alone-topbar-right">
            <AnimationBadge task={task} playable={!!image?.posterUrl} />

            <div className="zoom-control">
              <button
                type="button"
                className="paper zoom-fit-btn"
                onClick={this.handleFitToView}
              >
                <Icon name="focus" className="zoom-focus-icon" />
                <span className="zoom-percent">
                  {Math.round(zoom * 100)}
                  %
                </span>
              </button>
              <button
                type="button"
                className="paper zoom-in-btn"
                onClick={this.handleZoomIn}
                disabled={zoom >= ZOOM_MAX}
              >
                +
              </button>
              <button
                type="button"
                className="paper zoom-out-btn"
                onClick={this.handleZoomOut}
                disabled={zoom <= ZOOM_MIN}
              >
                -
              </button>
              <span className="zoom-divider" aria-hidden="true" />
              <button
                type="button"
                className="zoom-actual-btn"
                onClick={this.handleActualSize}
              >
                1:1
              </button>
            </div>
          </div>
        </div>

        <div className="alone-bottom-dock">
          <RadioGroup
            className="material-list"
            data={VIEWER_MATERIALS}
            value={material}
            renderItem={renderMaterialItem}
            onChange={this.handleMaterialChange}
          />

          <div className="alone-controls-pill">
            <div className="paper alone-options">
              <TargetTypeSelect
                animated={!!sourceImage.posterUrl}
                firstFrameOnly={options.firstFrameOnly}
                sourceExt={sourceImage.ext}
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
            <span className="alone-dock-divider" aria-hidden="true" />
            <SizeReduce task={task} />
          </div>
        </div>
      </>
    )
  }

  render() {
    const { task, onClose } = this.props
    const { imageStage, material } = this.state

    /**
     * image that show in imageViewer
     */
    let image: IImageFile | undefined
    if (task) {
      image = imageStage === ImageStage.afterOptimized
        ? task.optimized
        : task.image
    }

    return (
      <Modal className="alone-modal" visible={!!task} onClose={onClose}>
        <Comparison
          task={task}
          stage={imageStage}
          material={material}
          viewerRef={this.viewerRef}
          onZoomChange={this.handleZoomChange}
          onImageDimensions={this.handleImageDimensions}
        />
        {
          task && this.renderHeader(task)
        }
        {
          task && this.renderControllers(image)
        }
      </Modal>
    )
  }
}

export default connect<IAloneProps, IAloneDispatchProps, Record<string, never>, IState>((state) => ({
  task: getActiveTask(state),
  hdrPreview: state.globals.outputPreferences.hdrPreview ?? true,
  optionsVisible: state.globals.optionsVisible,
}), (dispatch) => ({
  onClose() {
    dispatch(actions.taskDetail(null))
  },
  onOpenSettings() {
    dispatch(actions.optionsVisible(true))
  },
  onSave(image: IImageFile, type: SaveType) {
    apis.fileSave([image], type)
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
