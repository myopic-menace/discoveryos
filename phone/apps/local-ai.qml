//@ pragma AppId org.discoveryos.LocalAI
import QtQuick
import Quickshell
import Quickshell.Io

// Local AI on the phone is the desktop's Local AI: discoveryos-ai carries
// the messages, and this window shows them.
ShellRoot {
  id: root
  property var state: ({ linked: true, linking: false, reach: "ok", busy: false, error: "", messages: [] })
  property bool ready: false
  property bool about: false
  readonly property var messages: state.messages
  readonly property string here: Quickshell.env("DISCOVERYOS_PHONE") || "/usr/lib/discoveryos-phone"

  function say(what) { bridge.write(JSON.stringify(what) + "\n") }
  function send() {
    const text = ask.text.trim()
    if (!text || state.busy) return
    say({ do: "ask", text: text })
    ask.text = ""
  }
  // SimpleX's marks (*bold*, _italic_, `code`) and links, in Qt's words.
  function shown(text) {
    return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
      .replace(/(https?:\/\/[^\s<]+[^\s<.,;:!?)])/g, '<a href="$1">$1</a>')
      .replace(/`([^`\n]+)`/g, "<code>$1</code>")
      .replace(/(^|[\s(])\*([^\s*][^*\n]*)\*(?=$|[\s).,;:!?])/gm, "$1<b>$2</b>")
      .replace(/(^|[\s(])_([^\s_][^_\n]*)_(?=$|[\s).,;:!?])/gm, "$1<i>$2</i>")
      .replace(/\n/g, "<br>")
  }

  Process {
    id: bridge
    running: true
    stdinEnabled: true
    command: [root.here + "/discoveryos-ai", "run"]
    stdout: SplitParser {
      onRead: line => {
        try { root.state = JSON.parse(line); root.ready = true } catch (e) { console.warn("discoveryos-ai said: " + line) }
      }
    }
    onExited: {
      root.ready = true
      if (!root.state.error) root.state = Object.assign({}, root.state, { busy: false, reach: "no", error: "Local AI closed. Open it again." })
    }
  }

  FloatingWindow {
    id: window
    title: "Local AI"
    color: Look.bg
    implicitWidth: 405; implicitHeight: 860
    onVisibleChanged: if (!visible) Qt.quit()

    // --- linked: the conversation
    Item {
      anchors.fill: parent
      visible: root.ready && root.state.linked && !root.about
      Words { x: Look.edge + 2; y: 22; text: "Local AI"; font.pixelSize: 21; font.weight: Font.Medium }
      Round { id: fresh; anchors { right: parent.right; rightMargin: 8 } y: 12; icon: "pencil"; label: "New chat"; onTapped: root.say({ do: "new" }) }
      Item {
        anchors { right: fresh.left; verticalCenter: fresh.verticalCenter }
        width: pcRow.width + 12; height: 48
        Row {
          id: pcRow
          anchors.verticalCenter: parent.verticalCenter
          spacing: 8
          Glyph { name: "pc"; size: 21; color: root.state.reach === "no" ? Look.bad : Look.dim; anchors.verticalCenter: parent.verticalCenter }
          Words { text: "Your PC"; color: root.state.reach === "no" ? Look.bad : Look.dim; anchors.verticalCenter: parent.verticalCenter }
        }
        MouseArea { anchors.fill: parent; onClicked: root.about = true }
      }

      ListView {
        id: list
        anchors { left: parent.left; right: parent.right; top: parent.top; topMargin: 72; bottom: note.top; bottomMargin: 8 }
        clip: true
        spacing: 16
        boundsBehavior: Flickable.StopAtBounds
        model: ScriptModel { values: root.messages.map((m, i) => i) }
        onCountChanged: Qt.callLater(positionViewAtEnd)
        onHeightChanged: Qt.callLater(positionViewAtEnd)
        delegate: Item {
          id: row
          required property int modelData
          readonly property var m: root.messages[modelData] || ({ me: false, text: "" })
          width: list.width
          height: bubble.height
          Rectangle {
            id: bubble
            x: row.m.me ? row.width - width - Look.edge : Look.edge
            width: row.m.me ? Math.min(words.implicitWidth + 32, row.width * 0.78) : row.width - 2 * Look.edge
            height: words.height + (row.m.me ? 22 : 0)
            radius: Look.radius
            bottomRightRadius: 4
            color: row.m.me ? Look.mine : "transparent"
            TextEdit {
              id: words
              x: row.m.me ? 16 : 2; y: row.m.me ? 11 : 0
              width: parent.width - 2 * x
              readOnly: true; selectByMouse: false
              wrapMode: TextEdit.Wrap
              textFormat: TextEdit.RichText
              text: "<style>a{color:" + Look.accent + "}</style>" + root.shown(row.m.text)
              color: Look.text
              font.family: Look.font; font.pixelSize: 17
              onLinkActivated: link => Qt.openUrlExternally(link)
            }
          }
        }
      }

      Words {
        id: note
        x: Look.edge + 2
        width: parent.width - 2 * x
        anchors { bottom: field.top; bottomMargin: said ? 12 : 0 }
        readonly property string said: root.state.error ? root.state.error : root.state.reach === "no" ? "Can't reach your PC" : root.state.busy ? (root.state.reach === "ok" ? "Thinking" : "Sending") : ""
        height: said ? 24 : 0
        color: root.state.reach === "no" ? Look.bad : Look.dim
        text: said
      }

      Rectangle {
        id: field
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: Look.edge; rightMargin: Look.edge; bottomMargin: 30 }
        height: Math.min(140, Math.max(56, ask.contentHeight + 32))
        radius: 28
        color: Look.card
        border { width: 1; color: Look.line }
        Flickable {
          anchors { fill: parent; leftMargin: 20; rightMargin: 60; topMargin: 15; bottomMargin: 15 }
          contentHeight: ask.contentHeight
          contentY: Math.max(0, contentHeight - height)
          clip: true
          TextEdit {
            id: ask
            width: parent.width
            wrapMode: TextEdit.Wrap
            textFormat: TextEdit.PlainText
            color: Look.text
            font.family: Look.font; font.pixelSize: 17
            Keys.onPressed: e => { if ((e.key === Qt.Key_Return || e.key === Qt.Key_Enter) && !(e.modifiers & Qt.ShiftModifier)) { root.send(); e.accepted = true } }
          }
        }
        Words { visible: !ask.text; x: 20; anchors.verticalCenter: parent.verticalCenter; text: "Ask"; color: Look.dim }
        TapHandler { onTapped: ask.forceActiveFocus() }
        Round {
          anchors { right: parent.right; rightMargin: 4; bottom: parent.bottom; bottomMargin: 4 }
          filled: true
          icon: root.state.busy ? "stop" : "up"
          label: root.state.busy ? "Stop" : "Send"
          onTapped: root.state.busy ? root.say({ do: "stop" }) : root.send()
        }
      }
    }

    // --- what "Your PC" leads to
    Page {
      visible: root.ready && root.state.linked && root.about
      title: "Your PC"
      onBack: root.about = false
      Card {
        Row1 { first: true; title: root.state.reach === "no" ? "Can't reach it" : "Linked"; icon: root.state.reach === "no" ? "warn" : "check"; iconColor: root.state.reach === "no" ? Look.bad : Look.ok }
      }
      Card {
        Row1 { first: true; pickable: true; title: unlink.sure ? "Tap again to unlink" : "Unlink this phone"; id: unlink; property bool sure: false; onTapped: { if (sure) { root.say({ do: "unlink" }); root.about = false } sure = !sure } }
      }
    }

    // --- not linked yet
    Page {
      visible: root.ready && !root.state.linked
      inner: false
      title: "Local AI"
      Words { text: "On your PC, open Local AI, Settings, Phone. Paste the link it shows."; color: Look.dim; width: parent.width; wrapMode: Text.Wrap; elide: Text.ElideNone }
      Rectangle {
        width: parent.width; height: 56; radius: 28
        color: Look.card; border { width: 1; color: Look.line }
        TextInput {
          id: address
          anchors { fill: parent; leftMargin: 20; rightMargin: 20 }
          verticalAlignment: TextInput.AlignVCenter
          clip: true
          color: Look.text
          font.family: Look.font; font.pixelSize: 17
          inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoPredictiveText
          onAccepted: go.tapped()
          TapHandler { onTapped: if (!address.text) address.paste() }
        }
        Words { visible: !address.text; x: 20; anchors.verticalCenter: parent.verticalCenter; text: "Paste here"; color: Look.dim }
      }
      Pill {
        id: go
        width: parent.width; implicitHeight: 52
        enabled: address.text.trim() !== "" && !root.state.linking
        text: root.state.linking ? "Linking" : "Link"
        onTapped: if (enabled) root.say({ do: "link", address: address.text.trim() })
      }
      Words { visible: text !== ""; text: root.state.error; color: Look.bad; width: parent.width; wrapMode: Text.Wrap; elide: Text.ElideNone }
    }
  }
}
