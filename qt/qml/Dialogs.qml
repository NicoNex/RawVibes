import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import RawVibes

// The dialogs Rust asks for (files and folders are native on every platform). Each answers its
// request's id with the chosen paths or the typed name; Rust knows what to do with it.
Item {
    id: dl
    property var req: ({})
    function answer(args) {
        if (req.id === undefined) return
        args.id = req.id
        req = ({})
        Store.cmd("dialogAnswer", args)
    }
    function cancel() { answer({ cancelled: true }) }
    // Each part percent-encoded, so '#', '?' or '%' in a name stay part of the path (the drive's ':' kept).
    function folderUrl(p) {
        if (!p) return ""
        const enc = p.replace(/\\/g, "/").split("/").map(x => encodeURIComponent(x).replace(/%3A/g, ":")).join("/")
        return "file://" + (enc.startsWith("/") ? "" : "/") + enc
    }
    Connections {
        target: Backend
        function onDialog(kind, options) {
            // One at a time: a new request closes the pending one, which answers as cancelled. Its
            // dialog closes with no request left, so its rejected handler answers nothing.
            const old = dl.req
            dl.req = ({})
            for (const d of [file, folder, confirm, ask]) d.close()
            if (old.id !== undefined) Store.cmd("dialogAnswer", { id: old.id, cancelled: true })
            dl.req = JSON.parse(options)
            const r = dl.req
            if (kind === "folder") {
                folder.title = r.title || ""
                if (r.folder) folder.currentFolder = dl.folderUrl(r.folder)
                folder.open()
            } else if (kind === "confirm") {
                confirm.title = r.title || ""
                confirmText.text = r.body || ""
                confirmGo.text = r.action || "OK"
                confirm.open()
            } else if (kind === "presetName") {
                name.text = r.name || ""
                ask.open()
            } else {
                file.title = r.title || ""
                file.fileMode = kind === "save" ? FileDialog.SaveFile : kind === "openMany" ? FileDialog.OpenFiles : FileDialog.OpenFile
                file.nameFilters = (r.filters || []).concat([Store.tr("All files") + " (*)"])
                if (r.folder) file.currentFolder = dl.folderUrl(r.folder)
                file.selectedFile = r.name && r.folder ? dl.folderUrl(r.folder + "/" + r.name) : (r.name ? r.name : "")
                file.open()
            }
        }
    }
    DialogShell {
        id: confirm
        footer: DialogButtonBox {
            background: null
            Btn { text: Store.tr("Cancel"); DialogButtonBox.buttonRole: DialogButtonBox.RejectRole }
            Btn { id: confirmGo; highlighted: true; DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole }
        }
        onAccepted: dl.answer({})
        onRejected: dl.cancel()
        Label { id: confirmText; width: 340; wrapMode: Text.Wrap; color: Theme.text }
    }
    FileDialog {
        id: file
        onRejected: dl.cancel()
        onAccepted: {
            if (fileMode === FileDialog.OpenFiles) dl.answer({ paths: selectedFiles.map(Store.localPath) })
            else dl.answer({ paths: [Store.localPath(selectedFile)] })
        }
    }
    FolderDialog {
        id: folder
        onRejected: dl.cancel()
        onAccepted: dl.answer({ paths: [Store.localPath(selectedFolder)] })
    }
    DialogShell {
        id: ask
        title: Store.tr("Save Preset")
        standardButtons: Dialog.Save | Dialog.Cancel
        onAccepted: name.text.trim() !== "" ? dl.answer({ name: name.text }) : dl.cancel()
        onRejected: dl.cancel()
        Column {
            width: 320
            spacing: 10
            Label { width: parent.width; wrapMode: Text.Wrap; color: Theme.dim; text: Store.tr("The grade is saved with all its settings and can be applied to any photo.") }
            TextField { id: name; width: parent.width; Accessible.name: Store.tr("Preset name"); onAccepted: ask.accept() }
        }
        onOpened: { name.forceActiveFocus(); name.selectAll() }
    }
}
