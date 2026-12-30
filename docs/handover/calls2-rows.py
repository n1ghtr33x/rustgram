import re
W=''  # run from the root of the repository
def at(*places):
    out=[]
    for p in places:
        f,what=p.split('|')
        for i,l in enumerate(open(W+'src/'+f,encoding='utf-8'),1):
            if what in l: out.append(f'{f}:{i}'); break
        else: raise SystemExit('no '+p)
    return '; '.join(out)
HOOK='; пункт меню и сохранение — в wave15-calls2-hooks.patch'
YES='есть'; NO='нет'; PART='частично'
def table(doc, rows, cols):
    path=W+'docs/parity/'+doc
    s=open(path,encoding='utf-8',newline='').read()
    lines=s.split('\n')
    for head,(links,status,miss) in rows.items():
        hits=[i for i,l in enumerate(lines) if l.startswith('| '+head)]
        assert len(hits)==1,(head,len(hits))
        i=hits[0]; cr=lines[i].endswith('\r'); cells=lines[i].rstrip('\r').split(' | ')
        # function | reference | ours | status | missing | size | group
        o,st,m,size=cols
        if links: cells[o]=links
        cells[st]=status; cells[m]=miss
        if status==YES:
            tail=cells[size]; cells[size]='–' + (' |' if tail.endswith('|') else '')
        lines[i]=' | '.join(cells)+('\r' if cr else '')
    open(path,'w',encoding='utf-8',newline='').write('\n'.join(lines))
calls={
'Выбор источника показа с живыми превью':(at('calls/call_view.rs|fn look_at_screens','calls/call_video.rs|pub fn still'),YES,'–'),
'Перетаскивание окошка своего видео':(at('calls/call_view.rs|fn let_go','calls/call_view.rs|fn place'),YES,'–'),
'Полоски качества связи':('–',NO,'Невозможно с ntgcalls 4.0.0-rc02: библиотека сообщает о связи только состояние и вид (vendor/ntgcalls/include/ntgcalls.h, `ntg_connection_info`), уровня сигнала в ней нет'),
'Звонок на весь экран':(at('calls/window.rs|pub fn fill'),YES,'–'),
'Автоскрытие кнопок поверх видео':(at('calls/window.rs|const REST','calls/call_view.rs|pub fn call_panel'),YES,'–'),
'Живой фон полоски звонка':(at('calls/call.rs|"callBarBgMuted"')+'; '+at('calls/loudness.rs|pub fn waves','calls/loudness.rs|pub fn ground'),YES,'–'),
'Текстовый комментарий к низкой оценке':(None,PART,'Поле «Комментарий» готово в wave15-calls2-hooks.patch (messages/taps.rs), в ветке его ещё нет'),
'«Добавить людей»':(at('calls/link_call.rs|pub fn ask_more_people','calls/link_call.rs|fn grow_call','calls/link_call.rs|pub fn carry_call'),YES,'–'),
'Проверка разрешения Windows на микрофон':(at('calls/call.rs|fn is_microphone_shut','calls/call.rs|pub fn call_misses_microphone'),YES,'–'),
'Вопрос «завершить текущий звонок':(at('calls/group_call.rs|fn leaves','calls/link_call.rs|pub fn call_sure'),YES,'–'),
'Меню записи журнала':(at('calls/call_log.rs|fn talk_menu'),YES,'–'),
'Раздел «Активные видеочаты»':(at('calls/call_log.rs|fn live_rooms','calls/call_log.rs|lng_call_box_groupcalls_subtitle'),YES,'–'),
'Полоска видеочата под шапкой':(at('calls/group_view.rs|pub fn room_bar','calls/group_view.rs|fn room_faces'),YES,'–'),
'Войти от имени канала или от себя':(at('calls/join_as.rs|pub fn join_as_whom','calls/join_as.rs|pub fn join_as_box','calls/group_call.rs|pub fn open_room'),YES,'–'),
'Запланировать видеочат на время':(at('calls/planned.rs|pub fn plan_room','calls/group_call.rs|pub fn make_room'),YES,'–'),
'Панель запланированного видеочата':(at('calls/planned.rs|pub fn planned_body','calls/planned.rs|pub fn room_planned'),YES,'–'),
'Отменить запланированный видеочат':(at('calls/planned.rs|pub fn leave_planned'),YES,'–'),
'Трансляция из другого приложения':(at('calls/stream.rs|pub fn ask_stream','calls/stream.rs|pub fn stream_box'),YES,'–'),
'Просмотр трансляции (RTMP)':(at('calls/group_view.rs|lng_group_call_no_stream_admin','calls/group_view.rs|lng_group_call_rtmp_viewers','calls/group_call.rs|group.empty = clock'),YES,'–'),
'Общесистемная клавиша «говорить»':(at('calls/talk_key.rs|pub fn watch_talk_key','calls/talk_key.rs|pub fn talk_rows'),YES,'–'),
'Админ: отклонить чужую':(at('calls/group_call.rs|pub fn lower_hand','calls/group_view.rs|lng_group_call_context_remove_hand'),YES,'–'),
'Удалить участника из видеочата':(at('calls/link_call.rs|kickParticipantSure','calls/group_view.rs|lng_group_call_context_remove"'),YES,'–'),
'Меню участника: профиль':(at('calls/group_view.rs|"room-write"'),YES,'–'),
'Сетка из нескольких видео':(at('calls/group_call.rs|const MOST','calls/call_video.rs|pub fn put_frame','calls/group_view.rs|fn room_films'),PART,'Не больше 16 видео сразу (в эталоне предел сервера, 30); чья картинка чья, проверено только на примере без сети'),
'Надпись «видео на паузе»':(at('calls/group_view.rs|lng_group_call_video_paused'),YES,'–'),
'Видеочат на весь экран':(at('calls/window.rs|pub fn fill','calls/window.rs|pub fn call_fill'),YES,'–'),
'Подсказки у кнопок':(at('calls/group_view.rs|fn microphone_tip','calls/group_view.rs|let hint'),YES,'–'),
'Запись видеочата':(at('calls/planned.rs|pub fn ask_record','calls/planned.rs|pub fn record_box','calls/planned.rs|pub fn record_room'),YES,'–'),
'Сообщения в звонке':(at('calls/room_chat.rs|fn send_in_room','calls/room_chat.rs|fn room_smiles','calls/room_chat.rs|ReactionPanel'),PART,'Нет премиум-эмодзи и оформления текста. Удалять сообщения невозможно: в TDLib 1.8.61 `deleteGroupCallMessages` только для историй в прямом эфире (api.tl:13042)'),
'Платные сообщения и реакции':(None,NO,'Невозможно с TDLib 1.8.61: число звёзд у сообщения (api.tl:13016), реакции звёздами (13030) и цена (13102) описаны только для историй в прямом эфире, для видеочатов их нет'),
'Отдельные ссылки «для говорящих»':(at('calls/group_call.rs|pub fn take_room_link','calls/group_view.rs|"room-link-speaks"'),YES,'–'),
'Пригласить участников':(at('calls/link_call.rs|fn find_members','calls/link_call.rs|fn add_and_invite'),YES,'–'),
'Всплывающие сообщения':(at('calls/planned.rs|pub fn room_renamed','calls/group_call.rs|setupToasts','calls/group_call.rs|"lng_group_call_can_speak"'),YES,'–'),
'Полоска активного видеочата над чатами':(at('calls/group_view.rs|pub fn room_strip','calls/group_view.rs|pub fn room_waves','calls/loudness.rs|pub fn ground'),YES,'–'),
'Ссылка t.me/…?videochat':(None,PART,'Вопрос «Присоединиться?» и код «для говорящих» готовы в wave15-calls2-hooks.patch (telegram/requests.rs), в ветке их ещё нет'),
'Позвать людей (у них звонит)':(at('calls/link_call.rs|fn call_in','calls/link_call.rs|pub fn stop_ringing','calls/group_view.rs|fn ring_row'),YES,'–'),
'Свои устройства для звонков':(at('calls/mod.rs|fn call_devices','calls/call.rs|"call-devices-same"'),PART,'До перезапуска: запись в файл настроек — в wave15-calls2-hooks.patch (app/layout.rs)'),
'Превью камеры в настройках':(at('calls/call.rs|AddCameraSubsection'),YES,'–'),
'Открыть системные параметры звука':(at('calls/call.rs|"mmsys.cpl"'),YES,'–'),
}
settings={
'Индикатор уровня микрофона':(at('calls/call.rs|MicTester'),YES,'–'),
'Предпросмотр камеры в настройках':(at('calls/call.rs|AddCameraSubsection'),YES,'–'),
'Отдельные устройства для звонков':(at('calls/mod.rs|fn call_devices','calls/call.rs|"call-devices-same"'),PART,'Второй набор помнится до перезапуска; запись в файл настроек — в wave15-calls2-hooks.patch (app/layout.rs)'),
'Открыть системные настройки звука':(at('calls/call.rs|"mmsys.cpl"'),YES,'–'),
'Расшифровка и диктовка: модели':(None,NO,'Локальные модели речи: нужен движок распознавания, то есть новая зависимость в Cargo.toml; в Rustgram есть только облачная расшифровка голосовых (media/speech.rs)'),
}
if __name__=='__main__':
    table('04-calls-system.md',calls,(2,3,4,5))
    table('05-settings.md',settings,(2,3,4,5))
    path=W+'docs/parity/07-keys.md'
    s=open(path,encoding='utf-8',newline='').read()
    keys={
     '| Esc | Выйти из полноэкранного режима звонка':(at('calls/window.rs|pub fn fill'),'есть','работает (не буква)','–','–'),
     '| Глобальное сочетание push-to-talk':(at('calls/talk_key.rs|pub fn watch_talk_key'),'частично','работает: клавиша помнится по номеру','клавиша помнится до перезапуска: запись в файл настроек — в wave15-calls2-hooks.patch; Windows спрашивается только о выбранных клавишах 33 раза в секунду, а не перехватом всех','S'),
    }
    lines=s.split('\n')
    for head,(ours,st,ru,miss,size) in keys.items():
        i,=[i for i,l in enumerate(lines) if l.startswith(head)]
        cr=lines[i].endswith('\r'); cells=lines[i].rstrip('\r').split(' | ')
        cells[4:]=[ours,st,ru,miss,size+' |']
        lines[i]=' | '.join(cells)+('\r' if cr else '')
    open(path,'w',encoding='utf-8',newline='').write('\n'.join(lines))
