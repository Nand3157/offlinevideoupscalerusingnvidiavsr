from __future__ import annotations

import os
from pathlib import Path
import sys
import tempfile

from PySide6.QtCore import Qt, QSettings, QThread, Signal, QProcess, QTimer
from PySide6.QtGui import QPixmap
from PySide6.QtWidgets import (QApplication, QMainWindow, QWidget, QVBoxLayout, QHBoxLayout,
    QLabel, QPushButton, QFileDialog, QTableWidget, QTableWidgetItem, QHeaderView,
    QAbstractItemView, QComboBox, QSpinBox, QDoubleSpinBox, QCheckBox, QGroupBox,
    QFormLayout, QSplitter, QProgressBar, QPlainTextEdit, QMessageBox, QDialog,
    QLineEdit, QScrollArea, QProgressDialog)

import core
import downloader


class Task(QThread):
    result = Signal(object)
    error = Signal(str)

    def __init__(self, fn, *args, parent=None):
        super().__init__(parent)
        self.fn, self.args = fn, args

    def run(self):
        try:
            self.result.emit(self.fn(*self.args))
        except Exception as exc:
            self.error.emit(str(exc))


class DownloadTask(QThread):
    progress = Signal(int)
    result = Signal(object)
    error = Signal(str)

    def __init__(self, asset, parent=None):
        super().__init__(parent)
        self.asset = asset

    def run(self):
        try:
            path = downloader.install(self.asset, self.progress.emit, self.isInterruptionRequested)
            self.result.emit(path)
        except Exception as exc:
            self.error.emit(str(exc))


class Window(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("VSR Studio")
        self.resize(1200, 820)
        self.settings = QSettings("LocalTools", "VSR Studio")
        self.tools = {n: self.settings.value(n, core.discover(exe)) for n, exe in
                      (("NVEncC", "NVEncC64.exe"), ("ffmpeg", "ffmpeg.exe"), ("ffprobe", "ffprobe.exe"))}
        self.jobs = []
        self.tasks = set()
        self.process = None
        self.active = None
        self.pending = []
        self.cancelled = False
        self.paused = False
        self.buffer = ""
        self.setAcceptDrops(True)
        root = QWidget()
        self.setCentralWidget(root)
        layout = QVBoxLayout(root)
        header = QHBoxLayout()
        title = QLabel("VSR Studio")
        title.setObjectName("title")
        header.addWidget(title)
        header.addWidget(QLabel("LOCAL VIDEO UPSCALING"))
        header.addStretch()
        self.button(header, "Tool settings", self.settings_dialog)
        layout.addLayout(header)
        split = QSplitter(Qt.Horizontal)
        layout.addWidget(split, 1)
        left = QWidget()
        ll = QVBoxLayout(left)
        ll.addWidget(QLabel("01   Batch queue"))
        drop = QLabel("Drop video files or folders here")
        drop.setObjectName("drop")
        drop.setAlignment(Qt.AlignCenter)
        drop.setMinimumHeight(64)
        ll.addWidget(drop)
        row = QHBoxLayout()
        self.button(row, "Add videos", self.add_files)
        self.button(row, "Add folder", self.add_folder)
        self.button(row, "Remove", self.remove)
        row.addStretch()
        ll.addLayout(row)
        self.table = QTableWidget(0, 4)
        self.table.setHorizontalHeaderLabels(["Source", "Video", "Status", "Output"])
        self.table.horizontalHeader().setSectionResizeMode(QHeaderView.Interactive)
        self.table.horizontalHeader().setStretchLastSection(True)
        self.table.setColumnWidth(0, 180)
        self.table.setColumnWidth(1, 115)
        self.table.setColumnWidth(2, 85)
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.SingleSelection)
        self.table.itemChanged.connect(self.edit_output)
        ll.addWidget(self.table, 2)
        actions = QHBoxLayout()
        self.button(actions, "Preview selected", self.preview)
        self.button(actions, "Compare frames", self.compare)
        self.button(actions, "Copy command", self.copy_command)
        actions.addStretch()
        ll.addLayout(actions)
        ll.addWidget(QLabel("Process log"))
        self.log = QPlainTextEdit()
        self.log.setReadOnly(True)
        self.log.setMaximumBlockCount(3000)
        ll.addWidget(self.log, 1)
        split.addWidget(left)
        right = QWidget()
        rl = QVBoxLayout(right)
        rl.addWidget(QLabel("02   Export settings"))
        group = QGroupBox("Video")
        form = QFormLayout(group)
        self.res = QComboBox()
        self.res.addItems(["1080p", "1440p", "4K", "Custom"])
        self.res.setCurrentIndex(2)
        form.addRow("Resolution", self.res)
        self.width = QSpinBox()
        self.height = QSpinBox()
        for spin, val in ((self.width, 3840), (self.height, 2160)):
            spin.setRange(2, 16384)
            spin.setValue(val)
            spin.setEnabled(False)
        dims = QHBoxLayout()
        dims.addWidget(self.width)
        dims.addWidget(QLabel("×"))
        dims.addWidget(self.height)
        form.addRow("Dimensions", dims)
        self.res.currentIndexChanged.connect(self.res_changed)
        self.algo = QComboBox()
        self.algo.addItems(["ngx-vsr", "lanczos", "npp_linear"])
        form.addRow("Resize filter", self.algo)
        self.quality = QSpinBox()
        self.quality.setRange(1, 4)
        self.quality.setValue(4)
        form.addRow("VSR quality", self.quality)
        self.strength = QDoubleSpinBox()
        self.strength.setRange(0, 1)
        self.strength.setSingleStep(.1)
        self.strength.setValue(1)
        form.addRow("VSR strength", self.strength)
        self.codec = QComboBox()
        self.codec.addItems(["HEVC 10-bit", "AV1 10-bit"])
        form.addRow("Codec", self.codec)
        self.preset = QComboBox()
        self.preset.addItems(["Balanced", "High quality", "Smaller file", "Custom"])
        form.addRow("Rate preset", self.preset)
        self.cq = QDoubleSpinBox()
        self.cq.setRange(1, 51)
        self.cq.setValue(23)
        form.addRow("VBR quality", self.cq)
        self.preset.currentIndexChanged.connect(self.preset_changed)
        self.cq.valueChanged.connect(lambda _: self.custom_rate())
        self.maxrate = QSpinBox()
        self.maxrate.setRange(0, 200000)
        self.maxrate.setSpecialValueText("Auto")
        self.maxrate.setSuffix(" kb/s")
        form.addRow("Max bitrate", self.maxrate)
        self.audio = QComboBox()
        self.audio.addItems(["Copy streams", "Encode AAC"])
        form.addRow("Audio", self.audio)
        self.hdr = QCheckBox("Preserve color / HDR tags")
        self.hdr.setChecked(True)
        form.addRow(self.hdr)
        rl.addWidget(group)
        pg = QGroupBox("Preview clip")
        pf = QFormLayout(pg)
        self.start = QDoubleSpinBox()
        self.start.setRange(0, 86400)
        self.start.setSuffix(" s")
        self.length = QSpinBox()
        self.length.setRange(1, 120)
        self.length.setValue(20)
        self.length.setSuffix(" s")
        pf.addRow("Start", self.start)
        pf.addRow("Length", self.length)
        rl.addWidget(pg)
        self.warning = QLabel("VSR requires a supported RTX GPU and driver. HDR filters may change color handling.")
        self.warning.setWordWrap(True)
        rl.addWidget(self.warning)
        self.button(rl, "Use Lanczos for testing", lambda: self.algo.setCurrentText("lanczos"))
        rl.addStretch()
        split.addWidget(right)
        split.setSizes([790, 370])
        self.progress = QProgressBar()
        self.progress.setRange(0, 1000)
        layout.addWidget(self.progress)
        bottom = QHBoxLayout()
        self.telemetry = QLabel("Ready")
        bottom.addWidget(self.telemetry, 1)
        self.startbtn = self.button(bottom, "Export queue", self.export)
        self.pausebtn = self.button(bottom, "Pause queue", self.toggle_pause)
        self.pausebtn.setEnabled(False)
        self.cancelbtn = self.button(bottom, "Cancel", self.cancel)
        self.cancelbtn.setEnabled(False)
        layout.addLayout(bottom)
        self.style()
        QTimer.singleShot(0, self.check_tools)

    def button(self, layout, name, fn):
        b = QPushButton(name)
        b.clicked.connect(fn)
        layout.addWidget(b)
        return b

    def style(self):
        self.setStyleSheet("""
        QWidget { background:#14191f; color:#e4eaf0; font-family:'Segoe UI'; font-size:13px; }
        QLabel#title { font-size:27px; font-weight:700; color:#a4e87b; }
        QLabel#drop { border:1px dashed #688374; border-radius:9px; color:#a4e87b; background:#1c2826; }
        QPushButton, QComboBox, QSpinBox, QDoubleSpinBox, QLineEdit { background:#222b34; border:1px solid #394753; border-radius:5px; padding:6px; }
        QPushButton:hover { background:#33434c; } QPushButton:disabled { color:#65717b; }
        QGroupBox { border:1px solid #34414b; border-radius:8px; margin-top:12px; padding:10px 5px 5px; font-weight:600; }
        QGroupBox::title { subcontrol-origin:margin; left:10px; padding:0 4px; }
        QTableWidget, QPlainTextEdit { background:#10151a; border:1px solid #34414b; border-radius:5px; }
        QHeaderView::section { background:#26313a; padding:6px; border:0; }
        QProgressBar { background:#222b34; border:0; border-radius:5px; text-align:center; min-height:17px; }
        QProgressBar::chunk { background:#86d866; border-radius:5px; }
        """)

    def background(self, fn, args, done, error=None):
        t = Task(fn, *args, parent=self)
        self.tasks.add(t)
        t.result.connect(done)
        t.error.connect(error or self.log.appendPlainText)
        t.finished.connect(lambda: self.tasks.discard(t))
        t.finished.connect(t.deleteLater)
        t.start()

    def check_tools(self):
        self.background(core.preflight, (self.tools["NVEncC"],), self.log.appendPlainText)
        def capability(supported):
            model = self.codec.model()
            model.item(1).setEnabled(supported is not False)
            if supported is False and self.codec.currentIndex() == 1:
                self.codec.setCurrentIndex(0)
            if supported is False:
                self.log.appendPlainText("AV1 encoding was not reported by the selected NVEncC device.")
        self.background(core.av1_support, (self.tools["NVEncC"],), capability)

    def settings_dialog(self):
        d = QDialog(self)
        d.setWindowTitle("Local tools")
        d.resize(720, 440)
        box = QVBoxLayout(d)
        fields = {}
        for name in self.tools:
            row = QHBoxLayout()
            row.addWidget(QLabel(name))
            fields[name] = QLineEdit(self.tools[name])
            row.addWidget(fields[name], 1)
            def browse(checked=False, n=name):
                path, _ = QFileDialog.getOpenFileName(d, "Select executable", "", "Executables (*.exe);;All files (*)")
                if path:
                    fields[n].setText(path)
            self.button(row, "Browse", browse)
            box.addLayout(row)
        download_row = QHBoxLayout()
        def download():
            def offer(asset):
                if not d.isVisible():
                    return
                size = asset["size"] / (1024 * 1024)
                answer = QMessageBox.question(d, "Download NVEncC",
                    f'Download official NVEncC {asset["tag"]} x64 ({size:.0f} MiB) from GitHub? '
                    "It will be verified and extracted into your local application data folder.")
                if answer != QMessageBox.Yes:
                    return
                progress = QProgressDialog("Downloading NVEncC...", "Cancel", 0, 100, d)
                progress.setWindowModality(Qt.WindowModal)
                progress.setAutoClose(False)
                progress.setMinimumDuration(0)
                task = DownloadTask(asset, self)
                self.tasks.add(task)
                progress.canceled.connect(task.requestInterruption)
                d.finished.connect(task.requestInterruption)
                def update(value):
                    if value < 0:
                        progress.setRange(0, 0)
                        progress.setLabelText("Extracting verified archive...")
                    else:
                        progress.setValue(value)
                def installed(path):
                    progress.close()
                    fields["NVEncC"].setText(path)
                    self.tools["NVEncC"] = path
                    self.settings.setValue("NVEncC", path)
                    self.check_tools()
                    report.setPlainText("NVEncC installed at\n" + path)
                def failed(message):
                    progress.close()
                    if not task.isInterruptionRequested():
                        QMessageBox.warning(d, "NVEncC download failed", message)
                task.progress.connect(update)
                task.result.connect(installed)
                task.error.connect(failed)
                task.finished.connect(lambda: self.tasks.discard(task))
                task.finished.connect(task.deleteLater)
                task.start()
            self.background(downloader.release, (), offer,
                lambda msg: QMessageBox.warning(d, "Release lookup failed", msg) if d.isVisible() else None)
        self.button(download_row, "Download official NVEncC", download)
        download_row.addStretch()
        box.addLayout(download_row)
        report = QPlainTextEdit()
        report.setReadOnly(True)
        box.addWidget(report)
        row = QHBoxLayout()
        self.button(row, "Run checks", lambda: self.background(core.preflight, (fields["NVEncC"].text(),), report.setPlainText))
        def save():
            for n, f in fields.items():
                self.tools[n] = f.text().strip()
                self.settings.setValue(n, self.tools[n])
            d.accept()
            self.check_tools()
        self.button(row, "Save", save)
        box.addLayout(row)
        d.exec()

    def res_changed(self, i):
        if i < 3:
            w, h = [(1920, 1080), (2560, 1440), (3840, 2160)][i]
            self.width.setValue(w)
            self.height.setValue(h)
        self.width.setEnabled(i == 3)
        self.height.setEnabled(i == 3)

    def preset_changed(self, i):
        if i < 3:
            self.cq.setValue([23, 18, 30][i])
            self.preset.blockSignals(True)
            self.preset.setCurrentIndex(i)
            self.preset.blockSignals(False)

    def custom_rate(self):
        if self.sender() == self.cq:
            self.preset.setCurrentIndex(3)

    def dragEnterEvent(self, event):
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event):
        self.ingest([u.toLocalFile() for u in event.mimeData().urls() if u.isLocalFile()])
        event.acceptProposedAction()

    def add_files(self):
        paths, _ = QFileDialog.getOpenFileNames(self, "Add videos", "", "Videos (*.mp4 *.mkv *.mov *.webm)")
        self.ingest(paths)

    def add_folder(self):
        path = QFileDialog.getExistingDirectory(self, "Add video folder")
        if path:
            self.ingest([path])

    def ingest(self, paths):
        found = []
        for path in paths:
            p = Path(path)
            candidates = p.rglob("*") if p.is_dir() else [p]
            found.extend(q.resolve() for q in candidates if q.is_file() and q.suffix.lower() in core.EXTENSIONS)
        known = {j["source"] for j in self.jobs}
        for p in sorted(set(found)):
            if str(p) in known:
                continue
            out = str(p.with_name(p.stem + "_upscaled.mkv"))
            job = dict(source=str(p), output=out, status="Queued", meta={}, result=None)
            self.jobs.append(job)
            self.refresh()
            if self.tools["ffprobe"]:
                def loaded(meta, j=job):
                    j["meta"] = meta
                    self.refresh()
                self.background(core.probe, (self.tools["ffprobe"], str(p)), loaded)

    def refresh(self):
        self.table.blockSignals(True)
        self.table.setRowCount(len(self.jobs))
        for r, j in enumerate(self.jobs):
            m = j["meta"]
            video = f'{m.get("width","?")}×{m.get("height","?")} {m.get("codec","")}' if m else "Unprobed"
            for c, value in enumerate((Path(j["source"]).name, video, j["status"], j["output"])):
                item = QTableWidgetItem(value)
                tip = j["source"] if c == 0 else str(value)
                if c == 1 and m:
                    tip = (f'{m.get("fps", 0):.3f} fps · {m.get("duration", 0):.1f}s\n'
                           f'Audio tracks: {m.get("audio")}\n'
                           f'{m.get("primaries")} / {m.get("transfer")} / {m.get("matrix")}')
                item.setToolTip(tip)
                if c != 3:
                    item.setFlags(item.flags() & ~Qt.ItemIsEditable)
                self.table.setItem(r, c, item)
        self.table.blockSignals(False)

    def edit_output(self, item):
        if item.column() == 3 and item.row() < len(self.jobs):
            self.jobs[item.row()]["output"] = item.text().strip()

    def selected(self):
        r = self.table.currentRow()
        return self.jobs[r] if 0 <= r < len(self.jobs) else None

    def remove(self):
        j = self.selected()
        if j and j is not self.active and j not in self.pending:
            self.jobs.remove(j)
            self.refresh()

    def options(self, preview=False):
        return core.Options(self.width.value(), self.height.value(), self.algo.currentText(),
            self.quality.value(), self.strength.value(), ["hevc", "av1"][self.codec.currentIndex()],
            self.cq.value(), self.maxrate.value(), ["copy", "aac"][self.audio.currentIndex()],
            self.hdr.isChecked(), preview, self.start.value(), self.length.value())

    def preview(self):
        j = self.selected()
        if not j:
            return
        p = Path(j["output"])
        target = p.with_name(p.stem + "_preview" + p.suffix)
        self.begin([(j, str(target), self.options(True))])

    def copy_command(self):
        j = self.selected()
        if not j:
            QMessageBox.information(self, "Copy command", "Select a queue item first.")
            return
        try:
            if j.get("last_command"):
                QApplication.clipboard().setText(j["last_command"])
                self.telemetry.setText("Last executed command copied")
                return
            args = core.command(self.tools["NVEncC"] or "NVEncC64.exe", j["source"],
                                j["output"], self.options())
            QApplication.clipboard().setText(core.display_command(args))
            self.telemetry.setText("Export command copied")
        except ValueError as exc:
            QMessageBox.warning(self, "Copy command", str(exc))

    def export(self):
        self.begin([(j, j["output"], self.options()) for j in self.jobs])

    def begin(self, items):
        if self.process or not items:
            return
        enc = self.tools["NVEncC"]
        try:
            if not enc or not Path(enc).is_file():
                raise ValueError("Configure NVEncC in Tool settings first.")
            targets = set()
            for j, target, opt in items:
                core.validate_target(target)
                key = os.path.normcase(os.path.abspath(target))
                if key in targets:
                    raise ValueError("Two jobs share an output path.")
                targets.add(key)
                core.command(enc, j["source"], target, opt)
        except ValueError as exc:
            QMessageBox.warning(self, "Cannot start", str(exc))
            return
        self.pending = list(items)
        self.paused = False
        self.pausebtn.setEnabled(True)
        self.pausebtn.setText("Pause queue")
        self.startbtn.setEnabled(False)
        self.cancelbtn.setEnabled(True)
        self.next_job()

    def next_job(self):
        if self.paused and self.pending:
            self.telemetry.setText("Queue paused between jobs")
            return
        if not self.pending:
            self.startbtn.setEnabled(True)
            self.pausebtn.setEnabled(False)
            self.cancelbtn.setEnabled(False)
            self.telemetry.setText("Queue finished")
            return
        j, target, opt = self.pending.pop(0)
        self.active = j
        self.target = target
        self.temp = core.partial_path(target)
        self.current_opt = opt
        self.cancelled = False
        self.buffer = ""
        try:
            core.validate_target(target)
            args = core.command(self.tools["NVEncC"], j["source"], self.temp, opt)
        except ValueError as exc:
            j["status"] = "Failed"
            self.log.appendPlainText(str(exc))
            self.active = None
            self.refresh()
            QTimer.singleShot(0, self.next_job)
            return
        self.last_command = core.display_command(args)
        j["last_command"] = self.last_command
        self.log.appendPlainText(self.last_command)
        j["status"] = "Running"
        self.refresh()
        self.progress.setValue(0)
        self.telemetry.setText(Path(j["source"]).name)
        p = QProcess(self)
        self.process = p
        p.setProcessChannelMode(QProcess.MergedChannels)
        p.readyReadStandardOutput.connect(self.read_output)
        p.finished.connect(self.finished)
        p.errorOccurred.connect(self.process_error)
        p.start(args[0], args[1:])

    def read_output(self):
        if not self.process:
            return
        chunk = bytes(self.process.readAllStandardOutput()).decode("utf-8", "replace")
        self.buffer += chunk
        import re
        parts = re.split(r"[\r\n]+", self.buffer)
        self.buffer = parts.pop()
        for line in parts:
            if line.strip():
                self.log.appendPlainText(line)
                pct, fps, eta, rate, size = core.parse_progress(line)
                if pct is not None:
                    self.progress.setValue(int(min(100, pct) * 10))
                    self.telemetry.setText("  ·  ".join(x for x in [f"{pct:.1f}%", fps, eta, rate, size] if x))

    def process_error(self, error):
        if error == QProcess.FailedToStart:
            self.log.appendPlainText("NVEncC could not start. Check its path and dependencies.")
            self.finished(-1, QProcess.CrashExit)

    def finished(self, code, status):
        if not self.process:
            return
        self.read_output()
        if self.buffer.strip():
            self.log.appendPlainText(self.buffer)
        j = self.active
        ok = code == 0 and not self.cancelled
        if ok:
            try:
                # On Windows rename refuses to overwrite an existing destination.
                os.rename(self.temp, self.target)
                j["result"] = (self.target, self.current_opt.start if self.current_opt.preview else 0)
                j["status"] = "Preview ready" if self.current_opt.preview else "Done"
                self.progress.setValue(1000)
            except OSError as exc:
                ok = False
                self.log.appendPlainText(str(exc))
        if not ok:
            j["status"] = "Cancelled" if self.cancelled else "Failed"
            try:
                Path(self.temp).unlink(missing_ok=True)
            except OSError as exc:
                self.log.appendPlainText(str(exc))
            if not self.cancelled and self.current_opt.algorithm == "ngx-vsr":
                self.warning.setText("Export failed. Check the log for the cause. For NGX initialization errors, check the RTX driver and DLLs, then try Lanczos.")
                self.log.appendPlainText("Use the Lanczos testing button to retry with a standard resizer.")
                self.pending.clear()
        p = self.process
        self.process = None
        self.active = None
        p.deleteLater()
        self.refresh()
        QTimer.singleShot(0, self.next_job)

    def cancel(self):
        self.pending.clear()
        self.paused = False
        if self.process:
            self.cancelled = True
            p = self.process
            p.terminate()
            QTimer.singleShot(3000, lambda: p.kill() if self.process is p and p.state() != QProcess.NotRunning else None)
        else:
            self.next_job()

    def toggle_pause(self):
        self.paused = not self.paused
        self.pausebtn.setText("Resume queue" if self.paused else "Pause queue")
        if not self.paused and not self.process:
            self.next_job()

    def compare(self):
        j = self.selected()
        if not j or not j["result"]:
            QMessageBox.information(self, "Compare", "Select a job with a completed preview or export.")
            return
        ff = self.tools["ffmpeg"]
        if not ff:
            QMessageBox.warning(self, "Compare", "Configure ffmpeg in Tool settings.")
            return
        output, offset = j["result"]
        tmp = tempfile.TemporaryDirectory()
        def frames():
            a, b = str(Path(tmp.name) / "source.png"), str(Path(tmp.name) / "output.png")
            core.extract_frame(ff, j["source"], offset, a)
            core.extract_frame(ff, output, 0, b)
            return a, b
        def show(paths):
            d = QDialog(self)
            d.setWindowTitle("Frame comparison")
            d.resize(1000, 400)
            row = QHBoxLayout(d)
            for label, path in zip(("Source", "Output"), paths):
                col = QVBoxLayout()
                col.addWidget(QLabel(label))
                pic = QLabel()
                pic.setPixmap(QPixmap(path).scaled(475, 330, Qt.KeepAspectRatio, Qt.SmoothTransformation))
                col.addWidget(pic)
                row.addLayout(col)
            d.exec()
            tmp.cleanup()
        def failed(msg):
            tmp.cleanup()
            QMessageBox.warning(self, "Frame extraction failed", msg)
        self.background(frames, (), show, failed)

    def closeEvent(self, event):
        if self.process or self.tasks:
            QMessageBox.information(self, "Work in progress", "Cancel the export or wait for local checks to finish before closing.")
            event.ignore()
        else:
            event.accept()


if __name__ == "__main__":
    app = QApplication(sys.argv)
    window = Window()
    window.show()
    sys.exit(app.exec())
