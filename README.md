# OMA Mini Info

## v3 (0.3.0) — common progress status (do not build v2 or older)

- Common progress status, strip-sized: no popup over the numbers. Saving, resetting position and quitting show working/done/error status phrases in the settings panel; a persistent system-read failure turns the gear into a warning sign with an explanation, and recovery is announced. Strip size, drag, click-through escapes and settings unchanged.
- 공통 진행 상태창(한 줄 표시용): 숫자 위에 팝업을 띄우지 않습니다. 저장·위치 초기화·종료는 설정 패널 상태 문구(진행 중/완료/실패)로 알리고, 시스템 정보를 계속 못 읽으면 ⚙가 ⚠로 바뀌며 이유를 보여주고, 다시 읽히면 알려줍니다. 띠 크기·드래그·클릭 통과 탈출·설정은 그대로입니다.
- Check: bottom version `omaminiinfo-v3 · v0.3.0` (strip corner / settings panel for Mini Info); start a long task and watch the status card, then its completion notice; force a failure (bad path/URL) and check the error notice stays until closed.

Tiny always-on-top strip with numbers only: CPU %, CPU temp, MEM %, DISK %,
GPU %, GPU temp, LAN down/up speed. One small line from the start (430×36).

- Drag anywhere on the strip (except the ⚙ button) to move it; position
  is saved and restored. If the saved spot is off-screen (monitor
  unplugged, resolution changed) it is pulled back onto a visible monitor.
- Right-click (or the small ⚙) opens settings: always-on-top (on by
  default), click-through, start on login, 1/2 lines, font size, opacity,
  refresh interval (default 1s), disk path, theme (10), English/Korean,
  reset position.
- Click-through escapes: opening settings always turns click-through off
  while the panel is open; hovering the ⚙ corner temporarily re-enables
  clicks so the gear can be pressed; and the tray icon (left-click =
  settings, menu = toggle click-through / reset position / quit) always
  works. You cannot get locked out.
- Start on login is registered only when you turn it on in settings and
  save (`~/.config/autostart/omaminiinfo.desktop`). Never auto-registered.
- GPU uses `nvidia-smi` when present; CPU temp uses hwmon/thermal sensors.
  Anything unavailable shows `-`.
- Settings: `~/.local/share/omaminiinfo/settings.json`.

## Build

```sh
./build-appimage.sh --install-deps --install
```

## 한국어

항상 위에 작게 숫자만 보여주는 한 줄 표시기입니다 (430×36). CPU %,
CPU 온도, 메모리 %, 디스크 %, GPU %, GPU 온도, LAN 업/다운 속도만
나옵니다. ⚙ 버튼을 뺀 띠 아무 곳이나 드래그로 옮기고 위치가 저장·복원
되며, 저장된 위치가 화면 밖이면 보이는 모니터 안으로 되돌립니다.
우클릭이나 작은 ⚙ 버튼으로 설정을 엽니다. 클릭 통과 중에도 ⚙ 모서리에
마우스를 올리거나 트레이 아이콘(왼쪽 클릭=설정, 메뉴=클릭 통과 전환/
위치 초기화/종료)으로 빠져나올 수 있고, 설정을 열면 클릭 통과가 자동으로
꺼집니다. 로그인 시 시작은 설정에서 켜고 저장해야 등록됩니다. GPU는
nvidia-smi, CPU 온도는 센서가 있을 때만 나오고 없으면 `-`로 표시됩니다.

omaminiinfo-v3 · v0.3.0
