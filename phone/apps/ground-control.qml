//@ pragma AppId org.discoveryos.GroundControl
import QtQuick
import Quickshell
import Quickshell.Io

ShellRoot {
  id: root
  property var s: null
  property var up: null
  property string page: ""
  property string doing: ""   // backup, restore
  property string said: ""
  readonly property string tool: Quickshell.env("DISCOVERYOS_PHONE_TOOL") || "discoveryos-phone"
  readonly property var troubles: s && s.troubles ? s.troubles : []

  function ago(at) {
    if (!at) return "Never"
    const then = new Date(at * 1000), now = new Date()
    const day = d => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
    const days = Math.round((day(now) - day(then)) / 86400000)
    return days <= 0 ? "Today" : days === 1 ? "Yesterday" : Qt.formatDate(then, "MMM d")
  }
  function look() { if (!status.running) status.running = true }
  function open(args) { Quickshell.execDetached(args) }
  function act(args) { root.said = ""; job.command = [root.tool].concat(args); job.running = true }

  Component.onCompleted: { look(); updates.running = true }
  Process {
    id: status
    command: [root.tool, "status"]
    stdout: SplitParser { onRead: l => { try { root.s = JSON.parse(l) } catch (e) {} } }
  }
  Process {
    id: updates
    command: [root.tool, "updates"]
    stdout: SplitParser { onRead: l => { try { root.up = JSON.parse(l) } catch (e) {} } }
  }
  Process {
    id: job
    stderr: StdioCollector { id: why; waitForEnd: true }
    onExited: code => {
      if (code !== 0) root.said = why.text.trim().split("\n").pop() || "That didn't work."
      else if (root.doing === "restore") root.said = "Your files are back."
      root.doing = ""
      root.look()
    }
  }
  Timer { interval: 5000; repeat: true; running: window.visible && root.page !== "help"; onTriggered: root.look() }

  FloatingWindow {
    id: window
    title: "Ground Control"
    color: Look.bg
    implicitWidth: 405; implicitHeight: 860
    onVisibleChanged: if (!visible) Qt.quit()

    Page {
      visible: root.page === ""
      inner: false
      title: "Ground Control"
      Card {
        Row1 {
          first: true
          visible: root.troubles.length === 0
          title: !root.s ? "Looking" : root.s.troubles === null ? "Couldn't check" : "All is well"
          icon: !root.s ? "" : root.s.troubles === null ? "warn" : "check"
          iconColor: root.s && root.s.troubles === null ? Look.bad : Look.ok
        }
        Repeater {
          model: root.troubles
          Row1 {
            required property var modelData
            required property int index
            first: index === 0
            title: modelData.name + " stopped"; icon: "warn"; iconColor: Look.bad
            button: modelData.restart ? "Restart" : "Fix"
            onTapped: modelData.restart ? root.open(["omamobile-reboot"]) : root.act(["fix", modelData.id])
          }
        }
        Row1 {
          visible: !!root.up && root.up.count > 0
          title: "Update ready"; button: "Update"
          onTapped: root.open(["omarchy-shell", "shell", "summon", "omamobile.update", "{}"])
        }
      }
      Card {
        Row1 { first: true; title: "Backup"; leads: true; value: root.doing === "backup" ? "Copying" : root.s ? root.ago(root.s.backup) : ""; onTapped: root.page = "backup" }
        Row1 { title: "Your apps"; leads: true; onTapped: root.open(["omamobile-settings", "--page", "apps"]) }
        Row1 { title: "Settings"; leads: true; onTapped: root.open(["omamobile-settings"]) }
        Row1 { title: "Personalization"; leads: true; onTapped: root.page = "looks" }
        Row1 { title: "Fix a problem"; leads: true; onTapped: root.page = "fix" }
        Row1 { title: "Help"; leads: true; onTapped: root.page = "help" }
      }
    }

    Page {
      visible: root.page === "backup"
      title: "Backup"
      onBack: { root.page = ""; root.said = "" }
      Card {
        Row1 { first: true; title: "Last backup"; value: root.s ? root.ago(root.s.backup) : "" }
        Row1 { title: "Drive"; value: root.s && root.s.drive ? root.s.drive : "Plug one in" }
      }
      Pill {
        width: parent.width; implicitHeight: 52
        enabled: !!root.s && !!root.s.drive && root.doing === ""
        text: root.doing === "backup" ? "Copying" : "Back up now"
        onTapped: { root.doing = "backup"; root.act(["backup"]) }
      }
      Pill {
        property bool sure: false
        width: parent.width; implicitHeight: 52; quiet: true
        enabled: !!root.s && !!root.s.drive && root.doing === ""
        text: root.doing === "restore" ? "Bringing back" : sure ? "Tap again to bring back" : "Bring files back"
        onTapped: { if (sure) { root.doing = "restore"; root.act(["restore"]) } sure = !sure }
      }
      Words { visible: text !== ""; width: parent.width; wrapMode: Text.Wrap; elide: Text.ElideNone; text: root.said; color: Look.dim }
    }

    Page {
      visible: root.page === "looks"
      title: "Personalization"
      onBack: root.page = ""
      Words { text: "Lock screen"; color: Look.dim; font.pixelSize: 15 }
      Card {
        Row1 { first: true; title: "Big clock"; pickable: true; chosen: !!root.s && root.s.lock === "clock"; onTapped: root.act(["lock", "clock"]) }
        Row1 { title: "Orbit"; pickable: true; chosen: !!root.s && root.s.lock === "orbit"; onTapped: root.act(["lock", "orbit"]) }
      }
      Words { text: "Wallpaper"; color: Look.dim; font.pixelSize: 15 }
      Grid {
        id: walls
        columns: 3; spacing: 10
        width: parent.width
        Repeater {
          model: ScriptModel { values: root.s ? root.s.wallpapers : [] }
          Rectangle {
            id: wall
            required property string modelData
            readonly property bool on: !!root.s && root.s.wallpaper === modelData
            width: (walls.width - 20) / 3; height: width * 1.9
            radius: 14; color: Look.card
            Image {
              anchors { fill: parent; margins: 3 }
              source: "file://" + wall.modelData.split("/").map(encodeURIComponent).join("/")
              sourceSize.height: 500
              fillMode: Image.PreserveAspectCrop; asynchronous: true
            }
            Rectangle { anchors.fill: parent; radius: 14; color: "transparent"; border { width: 3; color: wall.on ? Look.accent : Look.bg } }
            MouseArea { anchors.fill: parent; onClicked: root.act(["wallpaper", wall.modelData]) }
          }
        }
      }
    }

    Page {
      visible: root.page === "fix"
      title: "Fix a problem"
      onBack: root.page = ""
      Card {
        Row1 { first: true; title: "Wi-Fi, Bluetooth, sound, calls"; leads: true; onTapped: root.open(["omamobile-settings", "--page", "services"]) }
        Row1 { title: "Screen acts odd"; button: "Reload"; onTapped: root.open(["omarchy-restart-shell"]) }
        Row1 { id: again; property bool sure: false; title: "Anything else"; button: sure ? "Restart now" : "Restart"; onTapped: { if (sure) root.open(["omamobile-reboot"]); sure = !sure } }
      }
    }

    Page {
      visible: root.page === "help"
      title: "Help"
      onBack: root.page = ""
      Card {
        Repeater {
          model: [["All your apps", "Swipe up"], ["Go home", "Swipe up, from an app"], ["Open apps", "Swipe up and hold"], ["Buttons, messages", "Swipe down"], ["Go back", "Swipe in from the side"]]
          Row1 { required property var modelData; required property int index; first: index === 0; title: modelData[0]; value: modelData[1] }
        }
      }
    }
  }
}
