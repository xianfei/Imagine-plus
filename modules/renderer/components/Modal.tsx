import React, { PureComponent } from 'react'
import CSSTransition from 'react-transition-group/CSSTransition'
import TransitionGroup from 'react-transition-group/TransitionGroup'
import classnames from 'classnames'
import Portal from './Portal'
import Icon from './Icon'

import './Modal.less'
import { Empty } from '../../common/types'

interface IModalProps {
  visible: boolean
  className?: string
  onClose?(): void
}

export default class Modal extends PureComponent<IModalProps, Empty> {
  render() {
    const isMac = navigator.platform.startsWith('Mac')
    return (
      <Portal>
        <TransitionGroup
          className={classnames('modal-container', this.props.className)}
        >
          {
            this.props.visible ? (
              <CSSTransition classNames="modal" timeout={500}>
                <div className="modal">
                  <button
                    type="button"
                    className={classnames('close', { '-mac': isMac })}
                    style={{ left: isMac ? '85px' : '5px' }}
                    onClick={this.props.onClose}
                  >
                    <Icon name="up" className="classic-back-icon" />
                    <Icon name="expand-more" className="modern-back-icon" />
                  </button>
                  {this.props.children}
                </div>
              </CSSTransition>
            ) : null
          }
        </TransitionGroup>
      </Portal>
    )
  }
}
