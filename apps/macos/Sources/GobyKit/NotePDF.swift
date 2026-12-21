import AppKit
import WebKit
import GobyCore

/// Exporting a note as a PDF: the note as HTML (`NoteHTML`), styled by Goby's stylesheet
/// and the user's (`ExportStyles`), laid out and paginated by WebKit offscreen, and printed to
/// a PDF. Links stay clickable, and the stylesheets decide the typography, the margins
/// (`@page`) and where pages may break; `--paper-size` picks the paper.
@MainActor
final class NotePDF: NSObject, WKNavigationDelegate {
    enum Failure: LocalizedError {
        case loading(Error?)
        case printing
        case timedOut

        var errorDescription: String? {
            switch self {
            case .loading(let error): return "The note couldn’t be laid out for the PDF." + (error.map { " " + $0.localizedDescription } ?? "")
            case .printing: return "The PDF couldn’t be made."
            case .timedOut: return "Making the PDF took too long."
            }
        }
    }

    /// The PDF for `note`, styled by the stylesheets.
    static func data(for note: Note, stylesheets: [String] = ExportStyles.stylesheets(),
                     completion: @escaping (Result<Data, Error>) -> Void) {
        render(html: NoteHTML.document(for: note, stylesheets: stylesheets), completion: completion)
    }

    /// The PDF of an HTML document.
    static func render(html: String, completion: @escaping (Result<Data, Error>) -> Void) {
        let job = NotePDF(completion: completion)
        active.insert(job)
        job.start(html)
    }

    /// Jobs under way, kept until they finish.
    private static var active: Set<NotePDF> = []
    static let timeout: TimeInterval = 60

    private let web: WKWebView
    private let window: NSWindow
    private let completion: (Result<Data, Error>) -> Void
    private var isFinished = false

    private init(completion: @escaping (Result<Data, Error>) -> Void) {
        self.completion = completion
        let configuration = WKWebViewConfiguration()
        configuration.suppressesIncrementalRendering = true
        web = WKWebView(frame: NSRect(x: 0, y: 0, width: 800, height: 1000), configuration: configuration)
        // The view sits in a window that's never shown, so it has somewhere to print from.
        window = NSWindow(contentRect: NSRect(x: -20_000, y: -20_000, width: 800, height: 1000), styleMask: [.borderless],
                          backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .aqua)
        super.init()
        window.contentView = web
        web.navigationDelegate = self
    }

    private func start(_ html: String) {
        web.loadHTMLString(html, baseURL: nil)
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.timeout) { [weak self] in self?.finish(.failure(Failure.timedOut)) }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // Once the fonts are in, read the paper the stylesheet asks for, then print.
        let script = "await document.fonts.ready; return getComputedStyle(document.documentElement).getPropertyValue('--paper-size');"
        webView.callAsyncJavaScript(script, arguments: [:], in: nil, in: .page) { [weak self] result in
            let value = (try? result.get()) as? String ?? ""
            self?.print(paper: ExportStyles.paperSize(value))
        }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        finish(.failure(Failure.loading(error)))
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        finish(.failure(Failure.loading(error)))
    }

    /// Links are for the PDF, not for following here.
    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
                 decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void) {
        decisionHandler(navigationAction.navigationType == .other ? .allow : .cancel)
    }

    private var outputURL: URL?

    private func print(paper: NSSize) {
        guard !isFinished else { return }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("goby-\(UUID().uuidString).pdf")
        outputURL = url
        let info = NSPrintInfo()
        info.orientation = paper.width > paper.height ? .landscape : .portrait
        info.paperSize = paper
        // The stylesheets' @page margins place the text.
        info.topMargin = 0
        info.bottomMargin = 0
        info.leftMargin = 0
        info.rightMargin = 0
        info.horizontalPagination = .fit
        info.verticalPagination = .automatic
        info.isHorizontallyCentered = false
        info.isVerticallyCentered = false
        info.jobDisposition = .save
        info.dictionary()[NSPrintInfo.AttributeKey.jobSavingURL] = url
        let operation = web.printOperation(with: info)
        operation.showsPrintPanel = false
        operation.showsProgressPanel = false
        operation.view?.frame = web.bounds
        operation.runModal(for: window, delegate: self, didRun: #selector(printOperationDidRun(_:success:contextInfo:)),
                           contextInfo: nil)
    }

    /// WebKit reports back from a thread of its own, so everything after this happens on the main thread.
    @objc private nonisolated func printOperationDidRun(_ operation: NSPrintOperation, success: Bool,
                                                        contextInfo: UnsafeMutableRawPointer?) {
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                guard success, let url = self.outputURL, let data = try? Data(contentsOf: url) else {
                    self.finish(.failure(Failure.printing))
                    return
                }
                self.finish(.success(data))
            }
        }
    }

    private func finish(_ result: Result<Data, Error>) {
        guard !isFinished else { return }
        isFinished = true
        if let outputURL { try? FileManager.default.removeItem(at: outputURL) }
        web.navigationDelegate = nil
        web.stopLoading()
        window.close()
        Self.active.remove(self)
        completion(result)
    }
}
