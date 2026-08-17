import { ref } from 'vue'
import { useMessage } from 'naive-ui'

export interface EntityDialogOptions<Row extends { id: string }, Form extends object> {
  /** 新建时的空白表单 */
  blank: () => Form
  /** 编辑时从行数据填充表单 */
  fill: (row: Row) => Form
  /** 新建提交（未提供时新建入口不可保存） */
  create?: (form: Form) => Promise<void>
  /** 编辑提交 */
  update?: (id: string, form: Form) => Promise<void>
  /** 校验：返回错误文案则中断保存（warning toast）；返回 null 通过 */
  validate?: (form: Form, editing: Row | null) => string | null
  /** 成功提示文案，默认 已添加 / 已保存 */
  successText?: { create?: string; update?: string }
}

// 「新增 / 编辑」弹窗生命周期：show / editing / form / saving 与
// openAdd / openEdit / save。校验规则与提交动作由各视图注入，
// 成功才关窗。替代散落各视图的手写弹窗样板。
export function useEntityDialog<Row extends { id: string }, Form extends object>(
  opts: EntityDialogOptions<Row, Form>,
) {
  const message = useMessage()
  const show = ref(false)
  const editing = ref<Row | null>(null)
  const form = ref<Form>(opts.blank())
  const saving = ref(false)

  function openAdd() {
    editing.value = null
    form.value = opts.blank()
    show.value = true
  }
  function openEdit(row: Row) {
    editing.value = row
    form.value = opts.fill(row)
    show.value = true
  }
  async function save() {
    if (saving.value) return
    if (opts.validate) {
      const err = opts.validate(form.value, editing.value)
      if (err) {
        message.warning(err)
        return
      }
    }
    saving.value = true
    try {
      if (editing.value) {
        await opts.update?.(editing.value.id, form.value)
        message.success(opts.successText?.update ?? '已保存')
      } else {
        await opts.create?.(form.value)
        message.success(opts.successText?.create ?? '已添加')
      }
      show.value = false
    } catch (e) {
      message.error('保存失败：' + String(e))
    } finally {
      saving.value = false
    }
  }

  return { show, editing, form, saving, openAdd, openEdit, save }
}
